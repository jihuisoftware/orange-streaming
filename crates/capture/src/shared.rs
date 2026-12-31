//! A room can have several processes and several layouts. Only the elected
//! source process touches the device. Each client pulls at most one snapshot
//! at a time, without a frame queue in the acquisition thread.
use super::{Latest, Scope, Source, Target, acquire};
use crate::audio::{
    Track,
    relay::{self, Endpoint},
};
#[cfg(windows)]
#[path = "shared/named_pipe.rs"]
mod transport;
#[cfg(unix)]
#[path = "shared/local_socket.rs"]
mod transport;
use hmac::{Hmac, KeyInit, Mac};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{self, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Arc, Mutex, OnceLock, Weak},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::{sleep, timeout},
};
use transport::{Client, Listener, Server};

type Key = [u8; 32];
const DEADLINE: Duration = Duration::from_secs(1);
const SAME: u8 = 0;
const IMAGE: u8 = 1;
const WAIT: u8 = 2;
const MISSING: u8 = 3;
const ENDED: u8 = 4;
const HIDDEN: u8 = 5;
const RESIZING: u8 = 6;
const RECONNECTING: u8 = 7;
// Only allow-listed failure codes cross the process boundary.
const TERMINAL: &[&str] = &[
    "采集来源已关闭，请重新选择",
    "原窗口已关闭，请重新选择",
    "显示器已断开，请重新选择",
    "采集未收到新画面，请重新选择来源",
    "采集画面尺寸或格式不匹配",
    "采集帧池已失效，请重选来源",
    "窗口恢复失败，请重选",
    "无法创建采集会话",
    "无法开始采集，请检查系统权限",
    "采集尺寸超出限制，请调整后重选来源",
    "无法读取画面尺寸",
    "无法获取来源尺寸",
    "无法读取采集纹理",
    "读取显卡画面失败",
    "无法访问采集画面",
    "无法创建采集帧池",
    "请在「系统设置 → 隐私与安全性 → 屏幕与系统音频录制」中允许本应用，必要时重启后再选。",
    "摄像头未授权。请在「系统设置 → 隐私与安全性 → 摄像头」允许本应用，然后重新选择。",
    "原摄像头已断开或发生变化，请连接后重新选择",
    "该摄像头不支持所选分辨率，请调整采集宽度",
    "摄像头无法提供 BGRA 彩色画面",
    "原窗口或显示器已不可用，请重新选择",
    "所选窗口已隐藏或最小化",
    "无法开始屏幕采集，请检查录屏权限和来源状态",
    "采集已停止，请检查权限并重新选择来源",
    "无法启动指定摄像头，请检查设备占用和系统设置",
];
fn terminal_code(problem: Option<&str>) -> u8 {
    TERMINAL
        .iter()
        .position(|p| Some(*p) == problem)
        .map_or(ENDED, |i| 8 + i as u8)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    target: Input,
    key: Key,
}
// Retain the existing on-wire video specification. Sound subscriptions
// have a different schema and a separate key domain.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Input {
    Video(Target),
    Audio(Endpoint),
}
enum Producer {
    Video(Source),
    Audio(Result<Track, &'static str>),
}
fn mac(key: &[u8], fields: &[&[u8]]) -> Hmac<Sha256> {
    let mut m = Hmac::<Sha256>::new_from_slice(key).expect("HMAC key");
    for field in fields {
        m.update(field);
    }
    m
}
fn nonce() -> io::Result<Key> {
    let mut n = [0; 32];
    getrandom::fill(&mut n).map_err(|_| io::Error::other("随机数不可用"))?;
    Ok(n)
}
impl Scope {
    pub fn new(token: &str, worker: PathBuf) -> Self {
        Self {
            worker,
            key: mac(token.as_bytes(), &[b"orange-capture-room-v1"])
                .finalize()
                .into_bytes()
                .into(),
        }
    }
    /// For the isolated window diagnostic only. Wait for the producer to
    /// release its endpoint after both subscriptions have gone away. A
    /// presence check never authenticates, spawns or acquires the target.
    pub fn wait_released(&self, target: &Target, limit: Duration) -> io::Result<()> {
        Self::released(self.spec(target).address(), limit)
    }
    pub fn wait_audio_probe_released(&self, limit: Duration) -> io::Result<()> {
        Self::released(self.sound(&Endpoint::Probe {}).address(), limit)
    }
    fn released(name: String, limit: Duration) -> io::Result<()> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                timeout(limit, async {
                    loop {
                        match transport::open(&name).await {
                            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                            Err(e) if !transport::busy(&e) => return Err(e),
                            _ => sleep(Duration::from_millis(70)).await,
                        }
                    }
                })
                .await?
            })
    }
    fn spec(&self, target: &Target) -> Spec {
        let mut target = target.clone();
        // Size and rate are limits on a subscription, not new devices.
        if let Target::Camera { max_width, fps, .. } = &mut target {
            *max_width = 1920;
            *fps = 30;
        }
        let id = serde_json::to_vec(&target).expect("capture target");
        let key = mac(&self.key, &[b"source-v1", &id])
            .finalize()
            .into_bytes()
            .into();
        Spec {
            target: Input::Video(target),
            key,
        }
    }
    fn sound(&self, endpoint: &Endpoint) -> Spec {
        let id = serde_json::to_vec(endpoint).expect("audio endpoint");
        let key = mac(&self.key, &[b"audio-v1", &id])
            .finalize()
            .into_bytes()
            .into();
        Spec {
            target: Input::Audio(endpoint.clone()),
            key,
        }
    }
}
impl Spec {
    fn address(&self) -> String {
        Sha256::digest(self.key)
            .iter()
            .fold(String::new(), |mut s, b| {
                use std::fmt::Write;
                write!(s, "{b:02x}").unwrap();
                s
            })
    }
    fn start(&self, scope: &Scope) -> io::Result<()> {
        // Anonymous inherited stdin carries only this source's capability.
        // No room token, target or session secrets in command-line arguments.
        let mut command = Command::new(&scope.worker);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command
            .arg("--capture-source")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        #[cfg(unix)]
        std::thread::Builder::new()
            .name("capture-reaper".into())
            .spawn(move || {
                let _ = child.wait();
            })?;
        serde_json::to_writer(&mut input, self)?;
        input.write_all(b"\n")
    }
}

async fn authenticate_server(pipe: &mut Server, key: &Key) -> io::Result<()> {
    let a = nonce()?;
    pipe.write_all(&a).await?;
    let mut b = [0; 32];
    let mut proof = [0; 32];
    pipe.read_exact(&mut b).await?;
    pipe.read_exact(&mut proof).await?;
    mac(key, &[b"client", &a, &b])
        .verify_slice(&proof)
        .map_err(|_| io::ErrorKind::PermissionDenied)?;
    pipe.write_all(&mac(key, &[b"server", &a, &b]).finalize().into_bytes())
        .await
}
async fn authenticate_client(pipe: &mut Client, key: &Key) -> io::Result<()> {
    let mut a = [0; 32];
    let b = nonce()?;
    pipe.read_exact(&mut a).await?;
    pipe.write_all(&b).await?;
    pipe.write_all(&mac(key, &[b"client", &a, &b]).finalize().into_bytes())
        .await?;
    let mut proof = [0; 32];
    pipe.read_exact(&mut proof).await?;
    mac(key, &[b"server", &a, &b])
        .verify_slice(&proof)
        .map_err(|_| io::ErrorKind::PermissionDenied.into())
}

struct Broker {
    spec: Spec,
    instance: u64,
    source: OnceLock<Producer>,
    clients: Weak<()>,
}
impl Broker {
    async fn client(self: Arc<Self>, mut pipe: Server) -> io::Result<()> {
        timeout(DEADLINE, authenticate_server(&mut pipe, &self.spec.key)).await??;
        let _lease = self.clients.upgrade().ok_or(io::ErrorKind::BrokenPipe)?;
        let source = self.source.get_or_init(|| match &self.spec.target {
            Input::Video(target) => Producer::Video(acquire(target, None)),
            Input::Audio(endpoint) => Producer::Audio(endpoint.open()),
        });
        timeout(DEADLINE, pipe.write_u64_le(self.instance)).await??;
        let source = match source {
            Producer::Audio(input) => return relay::serve(&mut pipe, input).await,
            Producer::Video(source) => source,
        };
        let mut last = None;
        loop {
            match timeout(DEADLINE, pipe.read_u8()).await?? {
                1 => {}
                2 => last = None,
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
            let (code, frame) = packet(source, &last).await;
            timeout(DEADLINE, async {
                pipe.write_u8(code).await?;
                if let Some(Surface { img, .. }) = &frame {
                    pipe.write_u32_le(img.width()).await?;
                    pipe.write_u32_le(img.height()).await?;
                    pipe.write_all(img.as_raw()).await?;
                }
                Ok::<_, io::Error>(())
            })
            .await??;
            if code != SAME {
                last = frame;
            }
            if code == ENDED || code >= 8 {
                let _ = timeout(Duration::from_millis(200), pipe.read_u8()).await;
                return Ok(());
            }
        }
    }
}
struct Surface {
    img: Arc<RgbaImage>,
    instance: Option<u64>,
}
async fn packet(source: &Source, last: &Option<Surface>) -> (u8, Option<Surface>) {
    let start = Instant::now();
    loop {
        let sample = {
            let state = source.lock().unwrap();
            if state.ended {
                return (terminal_code(state.problem), None);
            }
            state.sample(Instant::now()).map(|img| Surface {
                img,
                instance: state.instance,
            })
        };
        match sample {
            // A resize or reconnect can finish between pulls. Signal the
            // discontinuity using the existing missing-frame response.
            Ok(ref next)
                if last
                    .as_ref()
                    .is_some_and(|old| old.instance != next.instance) =>
            {
                return (MISSING, None);
            }
            Ok(next)
                if last
                    .as_ref()
                    .is_none_or(|old| !Arc::ptr_eq(&old.img, &next.img)) =>
            {
                return (IMAGE, Some(next));
            }
            Ok(_) if start.elapsed() >= Duration::from_millis(60) => return (SAME, None),
            Ok(_) => sleep(Duration::from_millis(4)).await,
            Err(reason) => {
                let code = match reason {
                    "等待第一帧" => WAIT,
                    "窗口已隐藏或最小化" => HIDDEN,
                    "来源尺寸变更中" => RESIZING,
                    "摄像头中断，正在重连原设备" => RECONNECTING,
                    _ => MISSING,
                };
                return (code, None);
            }
        }
    }
}
pub async fn serve(raw: &str) -> io::Result<()> {
    let spec: Spec = serde_json::from_str(raw).map_err(|_| io::ErrorKind::InvalidInput)?;
    let valid = match &spec.target {
        Input::Video(t) => t.valid(),
        Input::Audio(e) => e.valid(),
    };
    if !valid {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(target_os = "macos")]
    if matches!(&spec.target, Input::Audio(_)) {
        // The dedicated broker's current-thread runtime serves all readers.
        crate::schedule_media_thread();
    }
    run(spec, OnceLock::new()).await
}
async fn run(spec: Spec, source: OnceLock<Producer>) -> io::Result<()> {
    // Election precedes device acquisition on both platforms.
    let listener = Listener::bind(&spec.address()).await?;
    run_listening(spec, source, listener).await
}
async fn run_listening(
    spec: Spec,
    source: OnceLock<Producer>,
    mut listener: Listener,
) -> io::Result<()> {
    let dedicated = source.get().is_none();
    let clients = Arc::new(());
    let broker = Arc::new(Broker {
        spec,
        source,
        clients: Arc::downgrade(&clients),
        instance: u64::from_le_bytes(nonce()?[..8].try_into().unwrap()),
    });
    let mut jobs = tokio::task::JoinSet::new();
    let mut check = tokio::time::interval(Duration::from_millis(50));
    let mut expiry = Instant::now() + Duration::from_secs(4);
    loop {
        tokio::select! {
            _=check.tick()=>{
                if Arc::strong_count(&clients)>1{
                    expiry=Instant::now()+Duration::from_millis(350);
                }else if Instant::now()>=expiry{
                    break;
                }else if dedicated && broker.source.get().is_some(){
                    // A client may have come and gone between two ticks.
                    expiry=expiry.min(Instant::now()+Duration::from_millis(350));
                }
            }
            ready=listener.accept()=>{
                if let Some(pipe)=ready? && jobs.len()<16 {
                    jobs.spawn(broker.clone().client(pipe));
                }
            }
            Some(_)=jobs.join_next()=>{}
        }
    }
    jobs.shutdown().await;
    drop(broker);
    if dedicated {
        // Keep the election lease until native callbacks and device handles
        // have retired, so a quick rebind cannot launch a second producer.
        super::wait_for_capture_shutdown(Duration::from_secs(3)).map_err(io::Error::other)?;
    }
    drop(listener);
    Ok(())
}

pub(crate) async fn sound_connection<T>(
    scope: &Scope,
    endpoint: &Endpoint,
    weak: &Weak<T>,
) -> io::Result<(
    impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    u64,
)> {
    let spec = scope.sound(endpoint);
    let mut pipe = timeout(Duration::from_secs(3), connect(scope, &spec, weak)).await??;
    let id = timeout(DEADLINE, pipe.read_u64_le()).await??;
    Ok((pipe, id))
}
async fn connect<T>(scope: &Scope, spec: &Spec, weak: &Weak<T>) -> io::Result<Client> {
    let path = spec.address();
    let mut spawned = false;
    loop {
        if weak.strong_count() == 0 {
            return Err(io::ErrorKind::Interrupted.into());
        }
        match transport::open(&path).await {
            Ok(mut pipe) => match authenticate_client(&mut pipe, &spec.key).await {
                Ok(()) => return Ok(pipe),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::BrokenPipe
                            | io::ErrorKind::UnexpectedEof
                            | io::ErrorKind::ConnectionReset
                    ) => {}
                Err(e) => return Err(e),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if !spawned {
                    spec.start(scope)?;
                    spawned = true;
                }
            }
            Err(e) if transport::busy(&e) => {}
            Err(e) => return Err(e),
        }
        sleep(Duration::from_millis(15)).await;
    }
}
fn image_len(w: u32, h: u32) -> io::Result<usize> {
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || w * h > 16 * 1024 * 1024 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((w * h * 4) as usize)
}
async fn pull(pipe: &mut Client, refresh: bool) -> io::Result<(u8, Option<RgbaImage>)> {
    pipe.write_u8(if refresh { 2 } else { 1 }).await?;
    let code = pipe.read_u8().await?;
    let image = if code == IMAGE {
        let w = pipe.read_u32_le().await?;
        let h = pipe.read_u32_le().await?;
        let mut bytes = vec![0; image_len(w, h)?];
        pipe.read_exact(&mut bytes).await?;
        Some(RgbaImage::from_raw(w, h, bytes).ok_or(io::ErrorKind::InvalidData)?)
    } else {
        None
    };
    Ok((code, image))
}
fn scaled(img: RgbaImage, target: &Target) -> RgbaImage {
    if let Target::Camera { max_width, .. } = target
        && img.width() > u32::from(*max_width)
    {
        let w = u32::from(*max_width);
        let h = (((img.height() * w + img.width() / 2) / img.width()) & !1).max(2);
        image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle)
    } else {
        img
    }
}
async fn subscribe(scope: &Scope, target: &Target, weak: &Weak<Mutex<Latest>>) -> io::Result<()> {
    let spec = scope.spec(target);
    let mut pipe = timeout(Duration::from_secs(3), connect(scope, &spec, weak)).await??;
    let id = timeout(DEADLINE, pipe.read_u64_le()).await??;
    let interval = match target {
        Target::Camera { fps, .. } => Duration::from_secs_f64(1. / f64::from(*fps)),
        _ => Duration::ZERO,
    };
    let mut refresh = false;
    while weak.strong_count() > 0 {
        let start = Instant::now();
        let (mut code, frame) = timeout(DEADLINE, pull(&mut pipe, refresh)).await??;
        let frame = frame.map(|img| Arc::new(scaled(img, target)));
        // A suspended subscriber can wake up with an old image in the pipe.
        // Clear its copy and request a complete, current snapshot on the next pull.
        refresh = code <= IMAGE && start.elapsed() > Duration::from_millis(500);
        if refresh {
            code = MISSING;
        }
        {
            let Some(shared) = weak.upgrade() else { break };
            let mut slot = shared.lock().unwrap();
            slot.instance = Some(id);
            match code {
                IMAGE => {
                    slot.frame = frame;
                    slot.problem = None;
                    slot.heartbeat = Some(Instant::now());
                }
                SAME if slot.frame.is_some() => slot.heartbeat = Some(Instant::now()),
                ENDED | 8..=u8::MAX => {
                    let reason = TERMINAL
                        .get(code.wrapping_sub(8) as usize)
                        .copied()
                        .unwrap_or("共享采集不可用，请检查设备和权限后重选来源");
                    slot.frame = None;
                    slot.problem = Some(reason);
                    slot.ended = true;
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
                _ => {
                    if slot.frame.take().is_some() {
                        slot.interruptions = slot.interruptions.wrapping_add(1);
                    }
                    slot.problem = Some(match code {
                        WAIT => "等待第一帧",
                        MISSING => "采集超时，等待恢复",
                        HIDDEN => "窗口已隐藏或最小化",
                        RESIZING => "来源尺寸变更中",
                        RECONNECTING => "摄像头中断，正在重连原设备",
                        _ => return Err(io::ErrorKind::InvalidData.into()),
                    });
                }
            }
        }
        let period = if code > IMAGE {
            Duration::from_millis(25)
        } else {
            interval
        };
        let wait = period.saturating_sub(start.elapsed());
        if !wait.is_zero() {
            sleep(wait).await;
        }
    }
    Ok(())
}
pub(super) fn receive(
    scope: &Scope,
    target: &Target,
    weak: &Weak<Mutex<Latest>>,
) -> Result<(), &'static str> {
    if !target.valid() {
        return Err("无效的采集来源");
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "共享采集线程初始化失败")?
        .block_on(subscribe(scope, target, weak))
        .map_err(|_| {
            weak.upgrade()
                .and_then(|s| {
                    let s = s.lock().unwrap();
                    if s.ended { s.problem } else { None }
                })
                .unwrap_or("共享采集已中断，请检查设备和权限后重选来源")
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Inputs;
    fn camera(width: u16, fps: u8) -> Target {
        Target::Camera {
            group: "private-mock-group".into(),
            stream: "color".into(),
            max_width: width,
            fps,
        }
    }
    #[test]
    fn sound_keys_isolate_devices_roles_and_rooms() {
        let a = Scope::new("one", PathBuf::new());
        let b = Scope::new("two", PathBuf::new());
        let mic = Endpoint::Microphone {
            device: "fixture".into(),
        };
        let input = a.sound(&mic);
        let other = Endpoint::Microphone {
            device: "other".into(),
        };
        let sys = Endpoint::System {
            device: "fixture".into(),
        };
        assert_ne!(input.address(), a.sound(&other).address());
        assert_ne!(input.address(), b.sound(&mic).address());
        assert_ne!(input.address(), a.sound(&sys).address());
        assert_ne!(input.address(), a.sound(&Endpoint::Probe {}).address());
        assert!(!input.address().contains("fixture"));
        for spec in [
            input,
            a.sound(&sys),
            a.sound(&Endpoint::Probe {}),
            a.spec(&camera(640, 15)),
        ] {
            let raw = serde_json::to_string(&spec).unwrap();
            let parsed: Spec = serde_json::from_str(&raw).unwrap();
            assert_eq!(parsed.address(), spec.address());
            assert_eq!(serde_json::to_string(&parsed).unwrap(), raw);
        }
    }

    #[tokio::test]
    async fn shared_microphone_updates_both_tracks_and_recovers_from_broker_loss() {
        use crate::audio::Kind;
        // An injected mock owns the endpoint before any subscriber starts.
        // No executable is supplied, so a failure cannot reach a device.
        let scope = Scope {
            key: nonce().unwrap(),
            worker: PathBuf::new(),
        };
        let id = "controlled-input";
        let endpoint = Endpoint::Microphone { device: id.into() };
        let open = || Track::start_in(Kind::Microphone, id.into(), Some(&scope)).unwrap();
        let start = || {
            tokio::spawn(run(
                scope.sound(&endpoint),
                OnceLock::from(Producer::Audio(Endpoint::Probe {}.open())),
            ))
        };
        let first = start();
        tokio::task::yield_now().await;
        let (a, b) = (open(), open());
        let read = || async {
            let (mut first_block, mut second_block) = (false, false);
            timeout(Duration::from_secs(4), async {
                loop {
                    // Poll only until each track has delivered its own block.
                    // The two frame rates do not have the same read cadence.
                    let x = a.read_block::<1920>();
                    let y = b.read_block::<1600>();
                    first_block |= x.pcm.iter().all(|&v| v > 0);
                    second_block |= y.pcm.iter().all(|&v| v > 0);
                    if first_block && second_block {
                        let shared = a.health().instance.unwrap();
                        assert_eq!(Some(shared), b.health().instance);
                        return shared;
                    }
                    sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap_or_else(|_| {
                panic!(
                    "previews={} {} {:?}, programme={} {} {:?}",
                    a.health().state,
                    first_block,
                    a.health().instance,
                    b.health().state,
                    second_block,
                    b.health().instance
                )
            })
        };
        if first.is_finished() {
            panic!("mock failed to bind");
        }
        let old = read().await;
        first.abort();
        assert!(first.await.unwrap_err().is_cancelled());
        timeout(Duration::from_millis(950), async {
            while a.health().instance.is_some() || b.health().instance.is_some() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        for t in [&a, &b] {
            let (pcm, reset) = t.read_signal();
            assert!(reset && pcm.iter().all(|&v| v == 0));
        }
        let second = start();
        tokio::task::yield_now().await;
        assert!(!second.is_finished());
        assert_ne!(read().await, old);
        assert_eq!(a.health().reconnects, 1);
        assert_eq!(b.health().reconnects, 1);
        drop((a, b));
        timeout(Duration::from_secs(3), second)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }

    #[test]
    fn terminal_errors_only_forward_known_diagnostics() {
        for (i, reason) in TERMINAL.iter().enumerate() {
            assert_eq!(terminal_code(Some(reason)), 8 + i as u8);
        }
        assert_eq!(terminal_code(None), ENDED);
        assert_eq!(
            terminal_code(Some("window title or local device name")),
            ENDED
        );
    }
    #[test]
    fn sharing_keys_respect_room_and_source_and_exclude_camera_caps() {
        // Negotiated caps do not change the physical reader.
        let a = Scope::new("room A", PathBuf::new());
        let b = Scope::new("room B", PathBuf::new());
        let first = a.spec(&camera(640, 15));
        let second = a.spec(&camera(1920, 30));
        let mut other = camera(640, 15);
        if let Target::Camera { stream, .. } = &mut other {
            *stream = "another".into();
        }
        assert_eq!(first.address(), second.address());
        assert_ne!(first.address(), b.spec(&camera(640, 15)).address());
        assert_ne!(first.address(), a.spec(&other).address());
        assert!(!first.address().contains("private"));
        assert!(image_len(8192, 8192).is_err() && image_len(1, u32::MAX).is_err());
        assert_eq!(image_len(1920, 1080).unwrap(), 1920 * 1080 * 4);
    }
    #[tokio::test]
    async fn competing_producer_and_wrong_client_never_open_device() {
        let spec = Scope {
            key: nonce().unwrap(),
            worker: PathBuf::new(),
        }
        .spec(&camera(640, 15));
        let clients = Arc::new(());
        let broker = Arc::new(Broker {
            spec,
            source: OnceLock::new(),
            clients: Arc::downgrade(&clients),
            instance: 8,
        });
        let name = broker.spec.address();
        let mut listener = Listener::bind(&name).await.unwrap();
        assert!(Listener::bind(&name).await.is_err());
        let mut client = transport::open(&name).await.unwrap();
        let server = listener.accept().await.unwrap().unwrap();
        let task = tokio::spawn(broker.clone().client(server));
        assert!(authenticate_client(&mut client, &[0; 32]).await.is_err());
        assert!(task.await.unwrap().is_err());
        assert!(broker.source.get().is_none());
    }
    #[tokio::test]
    async fn camera_snapshot_is_shared_across_rates_isolated_on_stalls_and_released() {
        let scope = Scope {
            key: nonce().unwrap(),
            worker: PathBuf::new(),
        };
        let source = Source::default();
        let publish = |colour: u8| {
            let img = RgbaImage::from_pixel(1280, 720, image::Rgba([colour, 50, 0, 255]));
            *source.lock().unwrap() = Latest {
                frame: Some(Arc::new(img)),
                heartbeat: Some(Instant::now()),
                ..Default::default()
            };
        };
        let spec = scope.spec(&camera(1280, 30));
        let address = spec.address();
        // This fixture has no executable to launch on a missed connection.
        // Await the actual listener rather than assuming a yield binds it.
        let listener = Listener::bind(&address).await.unwrap();
        let job = tokio::spawn(run_listening(
            spec,
            OnceLock::from(Producer::Video(source.clone())),
            listener,
        ));
        let mut draft = Inputs::default();
        let mut air = Inputs::default();
        draft.sync_in(
            [(1, camera(640, 15)), (2, camera(640, 15))].into(),
            Some(&scope),
        );
        air.sync_in([(9, camera(1280, 30))].into(), Some(&scope));
        publish(40);
        let (draft_ref, air_ref) = (&draft, &air);
        let device = &source;
        let wait = |colour: u8| async move {
            timeout(Duration::from_secs(3), async {
                loop {
                    // A healthy, static device keeps reporting its liveness.
                    // Only the explicit outage below stops this heartbeat.
                    device.lock().unwrap().heartbeat = Some(Instant::now());
                    let a = draft_ref.sample();
                    let b = air_ref.sample();
                    if a.frames
                        .get(&1)
                        .is_some_and(|f| f.get_pixel(0, 0)[0] == colour)
                        && b.frames
                            .get(&9)
                            .is_some_and(|f| f.get_pixel(0, 0)[0] == colour)
                    {
                        assert_eq!(a.instances[&1], b.instances[&9]);
                        assert_eq!(a.frames[&1].dimensions(), (640, 360));
                        assert_eq!(b.frames[&9].dimensions(), (1280, 720));
                        assert!(Arc::ptr_eq(&a.frames[&1], &a.frames[&2]));
                        break b.instances[&9];
                    }
                    sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap_or_else(|_| {
                panic!(
                    "missing colour {colour}, preview {:?}, programme {:?}",
                    draft_ref.sample().issues,
                    air_ref.sample().issues
                )
            })
        };
        let marker = wait(40).await;
        // A brief device pause must not tear down either subscription.
        sleep(Duration::from_millis(160)).await;
        for n in 100..124 {
            publish(n);
        }
        assert_eq!(wait(123).await, marker);
        source.lock().unwrap().heartbeat = Some(Instant::now() - Duration::from_secs(1));
        timeout(Duration::from_secs(2), async {
            while !air.sample().frames.is_empty() || !draft.sample().frames.is_empty() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        publish(202);
        assert_eq!(wait(202).await, marker);
        drop(draft);
        publish(210);
        let published = Instant::now();
        let deadline = Duration::from_millis(175);
        let mut first = None;
        loop {
            let picture = air.sample();
            let elapsed = published.elapsed();
            let colour = picture.frames.get(&9).map(|frame| frame.get_pixel(0, 0)[0]);
            if colour == Some(210) {
                first.get_or_insert(elapsed);
            }
            if elapsed >= deadline {
                eprintln!(
                    "Camera release {}",
                    serde_json::json!({
                        "arch":std::env::consts::ARCH,"os":std::env::consts::OS,
                        "first_us":first.map(|v|v.as_micros()),"observed_us":elapsed.as_micros(),
                        "last_colour":colour,"same_instance":picture.instances.get(&9)==Some(&marker)
                    })
                );
                assert_eq!(colour, Some(210));
                assert_eq!(picture.instances.get(&9), Some(&marker));
                assert!(
                    first.is_some_and(|at| at <= deadline),
                    "camera missed 175 ms window: {first:?}"
                );
                break;
            }
            sleep(Duration::from_millis(5).min(deadline - elapsed)).await;
        }
        drop(air);
        timeout(Duration::from_secs(2), job)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(transport::open(&address).await.is_err());
    }

    #[tokio::test]
    async fn reconnected_surface_between_pulls_flushes_each_readers_delayed_picture() {
        use orange_program::{
            scene::{Input, Scene, capture::Kind, timing::History},
            video::Rate,
        };
        let scope = Scope {
            key: nonce().unwrap(),
            worker: PathBuf::new(),
        };
        let target = camera(640, 15);
        let source = Source::default();
        let publish = |colour: u8| {
            *source.lock().unwrap() = Latest {
                instance: Some(Latest::next_surface()),
                frame: Some(Arc::new(RgbaImage::from_pixel(
                    32,
                    16,
                    image::Rgba([colour, 0, 0, 255]),
                ))),
                heartbeat: Some(Instant::now()),
                ..Default::default()
            };
        };
        publish(12);
        let spec = scope.spec(&target);
        let listener = Listener::bind(&spec.address()).await.unwrap();
        let job = tokio::spawn(run_listening(
            spec,
            OnceLock::from(Producer::Video(source.clone())),
            listener,
        ));
        let reader = || {
            let mut inputs = Inputs::default();
            inputs.sync_in(
                [(1, target.clone()), (2, target.clone())].into(),
                Some(&scope),
            );
            inputs
        };
        let (preview, air) = (reader(), reader());
        let mut scene = Scene::new(1, "test".into());
        scene
            .add(Input::Capture {
                source: Kind::Camera,
                stretch: true,
                standby_on_loss: true,
                target: Some(target.clone()),
            })
            .unwrap();
        scene.layers[0].video_delay_ms = 200;
        let mut history = History::default();
        let step = Rate::Fps25.samples() as u64;
        let wait_for = |colour| {
            let stream = air.slots[&1].1.clone();
            let device = source.clone();
            async move {
                timeout(Duration::from_secs(3), async {
                    loop {
                        device.lock().unwrap().heartbeat = Some(Instant::now());
                        if stream
                            .lock()
                            .unwrap()
                            .frame
                            .as_ref()
                            .is_some_and(|f| f.get_pixel(0, 0)[0] == colour)
                        {
                            break;
                        }
                        sleep(Duration::from_millis(5)).await;
                    }
                })
                .await
                .unwrap()
            }
        };
        wait_for(12).await;
        let initial = preview.sample_for(&scene).instances[&1];
        for n in 0..8 {
            let mut p = air.sample_for(&scene);
            history.apply(&scene, n * step, Rate::Fps25, &mut p.frames, &p.instances);
            assert_eq!(p.frames[&1].get_pixel(0, 0)[0], 12);
        }
        assert!(!history.status[&1].warming);
        // Replace the native surface atomically. Neither consumer polls
        // while the broker sends the gap and the fresh image.
        publish(224);
        wait_for(224).await;
        let fresh = reader();
        assert_eq!(fresh.sample().frames[&1].get_pixel(0, 0)[0], 224);
        // A raw inspector must see the resized surface without draining
        // the pending loss that belongs to the preview renderer.
        assert_eq!(preview.sample().frames[&1].get_pixel(0, 0)[0], 224);
        let gap = preview.sample_for(&scene);
        assert_eq!(gap.issues.len(), 2);
        assert!(gap.frames.is_empty());
        assert_eq!(
            preview.sample_for(&scene).frames[&1].get_pixel(0, 0)[0],
            224
        );
        let mut missed = air.sample_for(&scene);
        assert!(missed.frames.is_empty());
        history.apply(
            &scene,
            8 * step,
            Rate::Fps25,
            &mut missed.frames,
            &missed.instances,
        );
        assert!(history.status.is_empty());
        let mut resumed = air.sample_for(&scene);
        assert_eq!(resumed.instances[&1], initial);
        history.apply(
            &scene,
            9 * step,
            Rate::Fps25,
            &mut resumed.frames,
            &resumed.instances,
        );
        assert_eq!(resumed.frames[&1].get_pixel(0, 0)[0], 224);
        assert!(history.status[&1].warming);
        drop((fresh, preview, air));
        timeout(Duration::from_secs(3), job)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn unread_preview_does_not_block_current_full_hd_frames() {
        let scope = Scope {
            key: nonce().unwrap(),
            worker: PathBuf::new(),
        };
        let target = camera(1920, 30);
        let source = Source::default();
        let frame = |value: u8| {
            *source.lock().unwrap() = Latest {
                frame: Some(Arc::new(RgbaImage::from_pixel(
                    1920,
                    1080,
                    image::Rgba([value, 32, 140, 255]),
                ))),
                heartbeat: Some(Instant::now()),
                ..Default::default()
            };
        };
        let spec = scope.spec(&target);
        let name = spec.address();
        let key = spec.key;
        let server = tokio::spawn(run(spec, OnceLock::from(Producer::Video(source.clone()))));
        tokio::task::yield_now().await;
        let mut stalled = transport::open(&name).await.unwrap();
        authenticate_client(&mut stalled, &key).await.unwrap();
        let marker = stalled.read_u64_le().await.unwrap();
        frame(9);
        stalled.write_u8(1).await.unwrap();
        assert_eq!(stalled.read_u8().await.unwrap(), IMAGE);
        // Leave the whole RGBA payload unread. This must not back up the
        // device or queue stale frames in front of a separate live consumer.
        let mut air = transport::open(&name).await.unwrap();
        authenticate_client(&mut air, &key).await.unwrap();
        assert_eq!(air.read_u64_le().await.unwrap(), marker);
        let start = Instant::now();
        let mut worst = Duration::ZERO;
        for value in 10..40 {
            frame(value);
            let before = Instant::now();
            let (code, img) = timeout(DEADLINE, pull(&mut air, false))
                .await
                .unwrap()
                .unwrap();
            worst = worst.max(before.elapsed());
            assert_eq!(code, IMAGE);
            let img = img.unwrap();
            assert_eq!(img.dimensions(), (1920, 1080));
            assert_eq!(img.get_pixel(1919, 1079)[0], value);
        }
        eprintln!(
            "30 full HD frames with an unread preview: {:?}, max pull {:?}",
            start.elapsed(),
            worst
        );
        drop(air);
        timeout(Duration::from_secs(3), server)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        drop(stalled);
    }
}

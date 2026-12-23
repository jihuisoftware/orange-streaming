//! One 48 kHz ring per physical input. The producer never waits for a
//! subscriber. Each pull advances only that subscriber's cursor.
use super::{Buffer, Kind, MAX_FRAMES, Track};
use crate::{AUDIO_WORKERS, Scope};
use serde::{Deserialize, Serialize};
use std::{
    io,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    time::{sleep, timeout},
};

const DEADLINE: Duration = Duration::from_secs(1);
const MAX_AGE: Duration = Duration::from_millis(160);
const WAIT: u8 = 0;
const PCM: u8 = 1;
const RESET: u8 = 2;
const RETRY: u8 = 3;
const FAILED: u8 = 4;
// Keep the wire format independent of OS error text or device names.
const ERRORS: &[&str] = &[
    "音频输入不可用，请检查权限与设备后重新选择",
    "所选音频设备不可用",
    "设备类型不符",
    "无法激活音频设备，请检查权限",
    "无法初始化音频输入，请检查权限和占用",
    "无法启动所选音频设备",
    "麦克风未授权，请在系统设置中允许麦克风访问后重新选择",
    "系统音频未授权，请检查屏幕与系统音频录制权限后重新选择",
    "原麦克风不可用，请确认设备连接",
    "关联显示器已变化，请重新选择系统声音",
    "系统未提供 48 kHz 单声道浮点音频",
    "系统音频流已停止，请重新选择",
    "无法隔离工作台试听，请从 Orange Streaming.app 重新选择系统声音",
];
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "audio", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Endpoint {
    Microphone { device: String },
    System { device: String },
    Probe {},
}
impl Endpoint {
    pub(super) fn device(kind: Kind, device: String) -> Self {
        match kind {
            Kind::Microphone => Self::Microphone { device },
            Kind::System => Self::System { device },
        }
    }
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::Microphone { device } | Self::System { device } => {
                !device.trim().is_empty()
                    && device.len() <= 512
                    && !device.chars().any(char::is_control)
            }
            Self::Probe {} => true,
        }
    }
    pub(crate) fn open(&self) -> Result<Track, &'static str> {
        match self {
            Self::Microphone { device } => Track::start(Kind::Microphone, device.clone()),
            Self::System { device } => Track::start(Kind::System, device.clone()),
            Self::Probe {} => launch("audio-probe", probe),
        }
    }
}
type Owner = Weak<Mutex<Buffer>>;
// Only the synthetic device uses this clock. Every elapsed 10 ms produces
// exactly 480 samples, including after a late wake. No consumer can advance it.
fn probe(owner: Owner) {
    let mut n = 0u32;
    let result = run_probe_clock(|| {
        let Some(slot) = owner.upgrade() else {
            return false;
        };
        let pcm: [i16; 480] = std::array::from_fn(|_| {
            n = n % 30000 + 1;
            n as i16
        });
        let mut b = slot.lock().unwrap();
        if !b.opened {
            b.opened();
        }
        b.submit(&pcm, Instant::now(), false);
        true
    });
    if result.is_err()
        && let Some(slot) = owner.upgrade()
    {
        slot.lock().unwrap().disconnected("测试音频时钟无法运行");
    }
}

#[cfg(not(target_os = "macos"))]
fn run_probe_clock(mut publish: impl FnMut() -> bool) -> io::Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?
        .block_on(async {
            let mut next = tokio::time::Instant::now();
            loop {
                tokio::time::sleep_until(next).await;
                if !publish() {
                    return Ok(());
                }
                next += Duration::from_millis(10);
            }
        })
}

#[cfg(target_os = "macos")]
fn run_probe_clock(mut publish: impl FnMut() -> bool) -> io::Result<()> {
    use mach2::{
        kern_return::{KERN_ABORTED, KERN_SUCCESS},
        mach_time::*,
    };
    let mut scale = mach_timebase_info_data_t::default();
    // SAFETY: valid writable timebase storage, with no retained pointers.
    if unsafe { mach_timebase_info(&mut scale) } != KERN_SUCCESS
        || scale.numer == 0
        || scale.denom == 0
    {
        return Err(io::Error::other("invalid device clock"));
    }
    // Convert the full elapsed duration on each step. Mach ticks are not
    // necessarily nanoseconds on Apple Silicon.
    let origin = unsafe { mach_absolute_time() };
    let mut elapsed = 0u128;
    while publish() {
        elapsed += 10_000_000;
        let ticks = elapsed * u128::from(scale.denom) / u128::from(scale.numer);
        let deadline = origin
            .checked_add(u64::try_from(ticks).map_err(io::Error::other)?)
            .ok_or_else(|| io::Error::other("device clock overflow"))?;
        loop {
            // SAFETY: absolute deadline in the same timebase, no pointers.
            match unsafe { mach_wait_until(deadline) } {
                KERN_SUCCESS => break,
                KERN_ABORTED => continue,
                _ => return Err(io::Error::other("device timer interrupted")),
            }
        }
    }
    Ok(())
}
#[cfg(target_os = "macos")]
pub(crate) fn schedule_audio_thread() {
    unsafe extern "C" {
        fn qos_class_self() -> libc::c_uint;
        fn pthread_set_qos_class_self_np(class: libc::c_uint, relative: libc::c_int)
        -> libc::c_int;
    }
    // SAFETY: only the calling thread is affected. These threads perform
    // dedicated PCM work for their lifetime. Preserve a higher inherited QoS.
    unsafe {
        let requested = dispatch2::DispatchQoS::UserInitiated.0;
        if qos_class_self() < requested {
            let _ = pthread_set_qos_class_self_np(requested, 0);
        }
    }
}
fn launch(name: &str, run: impl FnOnce(Owner) + Send + 'static) -> Result<Track, &'static str> {
    let slot = Arc::new(Mutex::new(Buffer::default()));
    let owner = Arc::downgrade(&slot);
    let worker = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            #[cfg(target_os = "macos")]
            schedule_audio_thread();
            run(owner)
        })
        .map_err(|_| "无法创建共享音频线程")?;
    AUDIO_WORKERS.track(worker);
    Ok(Track(slot))
}

#[derive(Default)]
struct Cursor {
    next: u64,
    epoch: u64,
}
struct Packet {
    status: u8,
    skipped: u64,
    pcm: Vec<i16>,
}
impl Packet {
    fn empty(status: u8) -> Self {
        Self {
            status,
            skipped: 0,
            pcm: vec![],
        }
    }
    fn failed(reason: &str) -> Self {
        Self::empty(FAILED + ERRORS.iter().position(|e| *e == reason).unwrap_or(0) as u8)
    }
}
impl Cursor {
    fn read(&mut self, b: &Buffer, fresh: bool, now: Instant) -> Packet {
        if let Some(reason) = b.error {
            return if b.opened {
                Packet::empty(RETRY)
            } else {
                Packet::failed(reason)
            };
        }
        if !b.opened {
            return Packet::empty(WAIT);
        }
        let behind = b.total.wrapping_sub(self.next);
        let broken = self.epoch != b.epoch;
        self.epoch = b.epoch;
        self.next = b.total;
        // First connection and unmute establish a new lower bound. A slow
        // peer jumps live, never draining old audio into its new timeline.
        if fresh
            || behind > b.data.len() as u64
            || b.last
                .is_none_or(|at| now.saturating_duration_since(at) > MAX_AGE)
        {
            let mut p = Packet::empty(if fresh || broken || behind > 0 {
                RESET
            } else {
                PCM
            });
            if !fresh {
                p.skipped = behind;
            }
            return p;
        }
        let pcm = b
            .data
            .iter()
            .skip(b.data.len() - behind as usize)
            .copied()
            .collect();
        Packet {
            status: if broken { RESET } else { PCM },
            pcm,
            skipped: 0,
        }
    }
}
pub(crate) async fn serve(
    pipe: &mut (impl AsyncRead + AsyncWrite + Unpin),
    input: &Result<Track, &'static str>,
) -> io::Result<()> {
    let mut cursor = Cursor::default();
    let mut first = true;
    loop {
        let cmd = timeout(DEADLINE, pipe.read_u8()).await??;
        if !matches!(cmd, 1 | 2) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let start = Instant::now();
        let mut fresh = first || cmd == 2;
        first = false;
        let p = loop {
            let Ok(track) = input else {
                break Packet::empty(FAILED);
            };
            // Register under the same lock as the snapshot. A notification
            // between unlocking and the first poll cannot be lost.
            let (p, changed) = {
                let b = track.0.lock().unwrap();
                (
                    cursor.read(&b, fresh, Instant::now()),
                    b.change.clone().notified_owned(),
                )
            };
            fresh = false;
            if !p.pcm.is_empty()
                || p.status >= RESET
                || start.elapsed() >= Duration::from_millis(40)
            {
                break p;
            }
            let wait = Duration::from_millis(40).saturating_sub(start.elapsed());
            let _ = timeout(wait, changed).await;
        };
        let mut buf = Vec::with_capacity(11 + p.pcm.len() * 2);
        buf.push(p.status);
        buf.extend(p.skipped.to_le_bytes());
        buf.extend((p.pcm.len() as u16).to_le_bytes());
        buf.extend(p.pcm.iter().flat_map(|n| n.to_le_bytes()));
        timeout(DEADLINE, pipe.write_all(&buf)).await??;
        if p.status >= FAILED {
            // Named pipes discard unread bytes on close.
            let _ = timeout(Duration::from_millis(200), pipe.read_u8()).await;
            return Ok(());
        }
    }
}
async fn pull(pipe: &mut (impl AsyncRead + AsyncWrite + Unpin), fresh: bool) -> io::Result<Packet> {
    pipe.write_u8(if fresh { 2 } else { 1 }).await?;
    let status = pipe.read_u8().await?;
    let skipped = pipe.read_u64_le().await?;
    let len = usize::from(pipe.read_u16_le().await?);
    if len > MAX_FRAMES
        || (len != 0 && !matches!(status, PCM | RESET))
        || usize::from(status) >= ERRORS.len() + usize::from(FAILED)
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; 2 * len];
    pipe.read_exact(&mut bytes).await?;
    Ok(Packet {
        status,
        skipped,
        pcm: bytes
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect(),
    })
}
fn revision(owner: &Owner) -> Option<u64> {
    Some(owner.upgrade()?.lock().unwrap().epoch)
}
fn apply(b: &mut Buffer, p: Packet, id: u64, now: Instant) -> bool {
    match p.status {
        WAIT => {}
        RETRY => {
            b.opened = true;
            b.disconnected("音频中断，正在重连原设备");
        }
        PCM | RESET => {
            if b.instance != Some(id) {
                b.opened();
                b.instance = Some(id);
            }
            b.dropped = b.dropped.saturating_add(p.skipped);
            if !p.pcm.is_empty() {
                b.submit(&p.pcm, now, p.status == RESET);
            } else if p.status == RESET {
                b.active = false;
                b.data.clear();
                b.last = None;
                b.discontinuity = true;
            }
        }
        code => {
            b.opened = false;
            b.disconnected(ERRORS[usize::from(code - FAILED)]);
            return false;
        }
    }
    true
}
async fn listen(scope: &Scope, endpoint: &Endpoint, owner: &Owner) -> io::Result<()> {
    let (mut pipe, id) = crate::shared::sound_connection(scope, endpoint, owner).await?;
    let mut expected = None;
    while let Some(epoch) = revision(owner) {
        let at = Instant::now();
        let p = timeout(DEADLINE, pull(&mut pipe, expected != Some(epoch))).await??;
        let retry = p.status == RETRY;
        {
            let Some(shared) = owner.upgrade() else { break };
            let mut b = shared.lock().unwrap();
            // clear() may have raced a read that was already in flight.
            if (epoch != b.epoch || at.elapsed() > MAX_AGE) && p.status < FAILED {
                expected = None;
                b.data.clear();
                b.active = false;
                b.discontinuity = true;
                continue;
            }
            if !apply(&mut b, p, id, Instant::now()) {
                break;
            }
            expected = Some(b.epoch);
        }
        if retry {
            sleep(Duration::from_millis(50)).await;
        }
    }
    Ok(())
}
pub(super) fn subscribe(scope: &Scope, endpoint: Endpoint) -> Result<Track, &'static str> {
    if !endpoint.valid() {
        return Err("无效音频来源");
    }
    let scope = scope.clone();
    launch("audio-subscription", move |owner| {
        let mut attempt = 0;
        while owner.strong_count() > 0 {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .and_then(|rt| rt.block_on(listen(&scope, &endpoint, &owner)));
            if result.is_ok() {
                break;
            }
            let retry = {
                let Some(shared) = owner.upgrade() else { break };
                let mut b = shared.lock().unwrap();
                if b.last.is_some() {
                    attempt = 0;
                }
                b.disconnected("共享音频不可用，请检查采集程序或重新选择设备")
            };
            if !retry || !crate::retry_after(&owner, attempt) {
                break;
            }
            attempt = (attempt + 1).min(3);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_cursor_can_flush_and_fall_behind_without_affecting_the_other() {
        let mut source = Buffer::default();
        let now = Instant::now();
        source.opened();
        source.submit(&[1; 960], now, false);
        let mut slow = Cursor::default();
        let mut air = Cursor::default();
        assert!(air.read(&source, true, now).pcm.is_empty());
        assert!(slow.read(&source, true, now).pcm.is_empty());
        for n in 2..=21 {
            source.submit(&[n; 480], now, false);
            let p = air.read(&source, false, now);
            assert_eq!(p.status, PCM);
            assert_eq!(p.skipped, 0);
            assert_eq!(p.pcm, [n; 480]);
        }
        let gap = slow.read(&source, false, now);
        assert_eq!(gap.status, RESET);
        assert_eq!(gap.skipped, 9600);
        assert!(gap.pcm.is_empty());
        source.submit(&[22; 480], now, false);
        assert!(slow.read(&source, true, now).pcm.is_empty());
        assert_eq!(air.read(&source, false, now).pcm, [22; 480]);
        source.submit(&[23; 480], now, false);
        assert_eq!(slow.read(&source, false, now).pcm, [23; 480]);
        assert_eq!(air.read(&source, false, now).pcm, [23; 480]);
        source.submit(&[24; 480], now, false);
        let stale = air.read(&source, false, now + MAX_AGE + Duration::from_millis(1));
        assert!(stale.pcm.is_empty());
        assert_eq!(stale.status, RESET);
    }

    #[test]
    fn interruption_silences_every_queue_and_revocation_is_terminal() {
        let mut source = Buffer::default();
        let now = Instant::now();
        source.opened();
        let mut cursor = Cursor::default();
        let mut client = Buffer::default();
        assert!(apply(&mut client, cursor.read(&source, true, now), 71, now));
        source.submit(&[213; 1600 + super::super::SHARED_RESERVE], now, false);
        assert!(apply(
            &mut client,
            cursor.read(&source, false, now),
            71,
            now
        ));
        assert_eq!(client.take_block::<1600>(now), [213; 1600]);
        assert!(source.disconnected("unplugged"));
        assert!(apply(
            &mut client,
            cursor.read(&source, false, now),
            71,
            now
        ));
        assert_eq!(client.instance, None);
        assert_eq!(client.take_block::<1600>(now), [0; 1600]);
        assert!(client.discontinuity);
        source.opened();
        source.submit(&[-91; 1600 + super::super::SHARED_RESERVE], now, false);
        assert!(apply(
            &mut client,
            cursor.read(&source, false, now),
            71,
            now
        ));
        assert_eq!(client.instance, Some(71));
        assert_eq!(client.reconnects, 1);
        assert_eq!(client.take_block::<1600>(now), [-91; 1600]);
        source.opened = false;
        source.disconnected("private OS message");
        assert!(!apply(
            &mut client,
            cursor.read(&source, false, now),
            71,
            now
        ));
        assert_eq!(client.error, Some(ERRORS[0]));
        assert!(client.data.is_empty() && !client.opened);
    }

    #[tokio::test]
    async fn rejects_malformed_headers_before_allocating_payload() {
        for (status, n) in [(255u8, 0u16), (PCM, u16::MAX), (RETRY, 123), (FAILED, 2)] {
            let (mut a, mut b) = tokio::io::duplex(32);
            a.write_u8(status).await.unwrap();
            a.write_u64_le(0).await.unwrap();
            a.write_u16_le(n).await.unwrap();
            assert_eq!(
                pull(&mut b, false).await.err().unwrap().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    #[test]
    fn probe_and_device_wire_schemas_are_disjoint() {
        assert!(serde_json::from_str::<Endpoint>(r#"{"audio":"probe","device":"fake"}"#).is_err());
        for id in ["", "  ", "audio\nother", &"x".repeat(513)] {
            assert!(!Endpoint::device(Kind::Microphone, id.to_owned()).valid());
        }
    }
}

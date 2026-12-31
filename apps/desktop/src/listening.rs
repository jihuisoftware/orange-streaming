//! Playback of the authenticated, session-bound programme on the operator's output device.
#[cfg(windows)]
pub(crate) mod device;
#[cfg(target_os = "macos")]
#[path = "listening/apple.rs"]
pub(crate) mod device;
#[cfg(target_os = "macos")]
#[path = "listening/apple/route.rs"]
mod hal;
#[cfg(any(test, target_os = "macos"))]
mod route;
pub(crate) mod studio;
#[cfg(all(test, windows))]
mod tests;
#[cfg(windows)]
use crate::room::RoomStore;
use eframe::egui;
use orange_program::{
    canvas::Canvas,
    monitor_feed::{Block, RATE, SAMPLES, Tap, VERSION},
};
use serde_json::{Value, json};
use std::sync::mpsc;
use std::{
    collections::VecDeque,
    error::Error,
    io::{BufRead, BufReader, Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, PartialEq, Eq)]
pub struct Prefs {
    pub device: String,
    pub label: String,
    pub volume: u8,
    pub muted: bool,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            device: String::new(),
            label: String::new(),
            volume: 100,
            muted: false,
        }
    }
}
impl Prefs {
    pub(crate) fn gain(&self) -> u8 {
        if self.muted { 0 } else { self.volume.min(100) }
    }
}

#[derive(Default)]
struct Playback {
    connections: u64,
    clock: Option<(Instant, u64, u64)>,
    pictures: VecDeque<(u64, Arc<egui::ColorImage>)>,
    label: String,
    status: String,
    input_peak: u16,
    output_peak: u16,
    resets: u64,
    lag_ms: Option<u64>,
}
impl Playback {
    fn clear(&mut self) {
        self.clock = None;
        self.lag_ms = None;
        self.pictures.clear();
        self.input_peak = 0;
        self.output_peak = 0;
    }
    fn sample(&self) -> Option<u64> {
        let (at, sample, end) = self.clock?;
        let age = at.elapsed();
        if age > Duration::from_millis(220) {
            return None;
        }
        Some(
            sample
                .saturating_add((age.as_micros() * u128::from(RATE) / 1_000_000) as u64)
                .min(end.saturating_sub(1)),
        )
    }
    fn picture(&self) -> Option<(u64, Arc<egui::ColorImage>)> {
        let playing = self.sample()?;
        self.pictures
            .iter()
            .rev()
            .find(|(n, _)| *n <= playing && playing - *n < 9600)
            .cloned()
    }
}
trait Output {
    fn id(&self) -> &str;
    fn label(&self) -> &str;
    fn still_default(&self) -> Result<bool>;
    fn reset(&mut self) -> Result<()>;
    fn write(
        &mut self,
        sample: u64,
        pcm: &[i16; SAMPLES],
        gain: u8,
    ) -> Result<(bool, u16, Option<u64>)>;
}
impl Output for device::Sink {
    fn id(&self) -> &str {
        &self.id
    }
    fn label(&self) -> &str {
        &self.label
    }
    fn still_default(&self) -> Result<bool> {
        self.still_default()
    }
    fn reset(&mut self) -> Result<()> {
        self.reset()
    }
    fn write(
        &mut self,
        sample: u64,
        pcm: &[i16; SAMPLES],
        gain: u8,
    ) -> Result<(bool, u16, Option<u64>)> {
        let (reset, peak) = self.write(sample, pcm, gain)?;
        Ok((reset, peak, self.playing_sample()?))
    }
}
type OpenOutput = fn(&str) -> Result<Box<dyn Output>>;
fn native_output(id: &str) -> Result<Box<dyn Output>> {
    Ok(Box::new(device::Sink::open(id)?))
}
/// One explicitly selected signal, scoped to this session and canvas.
/// Changing it always requires another click to start playback.
#[derive(Default)]
struct Selector {
    session: String,
    canvas: Canvas,
    tap: Tap,
}
impl Selector {
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: &str,
        canvas: Canvas,
        stream: bool,
        recording: Option<Tap>,
    ) -> bool {
        let previous = self.tap;
        if self.session != session
            || self.canvas != canvas
            || self.tap == Tap::Stream && !stream
            || matches!(self.tap, Tap::Recording { .. }) && recording != Some(self.tap)
        {
            self.tap = Tap::Monitor;
            self.session = session.into();
            self.canvas = canvas;
        }
        if stream || recording.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.label("监听来源");
                for source in [Some(Tap::Monitor), stream.then_some(Tap::Stream), recording]
                    .into_iter()
                    .flatten()
                {
                    ui.selectable_value(&mut self.tap, source, source.label());
                }
            });
            match self.tap {
                Tap::Monitor => (),
                Tap::Stream => {
                    ui.weak("监听编码前的推流画面与声音，线路未发送时也可试听。");
                }
                Tap::Recording { .. } => {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "开启后会显示录像画面并播放录像混音，可能含未公开的内容。请使用耳机。暂停或停录将断开此监听。",
                    );
                }
            }
        }
        previous != self.tap
    }
}

struct Policy {
    tap: Tap,
    reconnect: bool,
    open: OpenOutput,
}
struct Control {
    policy: Policy,
    running: AtomicBool,
    gain: AtomicU8,
    resume_after_ms: AtomicU64,
    socket: Mutex<Option<TcpStream>>,
    state: Mutex<Playback>,
}
impl Control {
    // The UI is the only writer. After unmuting, skip anything captured
    // while local playback was muted, including queued network blocks.
    fn volume(&self, percent: u8) {
        let percent = percent.min(100);
        if self.gain.load(Ordering::Acquire) == 0 && percent != 0 {
            let boundary = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            self.resume_after_ms.store(boundary, Ordering::Release);
        }
        self.gain.store(percent, Ordering::Release);
    }
    fn gain_for(&self, captured_ms: u64) -> u8 {
        let gain = self.gain.load(Ordering::Acquire);
        if captured_ms <= self.resume_after_ms.load(Ordering::Acquire) {
            0
        } else {
            gain
        }
    }
}
struct Live {
    session: String,
    canvas: Canvas,
    control: Arc<Control>,
}
impl Live {
    fn start(
        addr: SocketAddr,
        token: String,
        session: String,
        canvas: Canvas,
        prefs: Prefs,
        ctx: egui::Context,
        policy: Policy,
    ) -> Self {
        let control = Arc::new(Control {
            policy,
            running: true.into(),
            gain: prefs.gain().into(),
            resume_after_ms: 0.into(),
            socket: Default::default(),
            state: Default::default(),
        });
        let inner = control.clone();
        let expected = session.clone();
        std::thread::spawn(move || {
            while inner.running.load(Ordering::Acquire) {
                let result = play(addr, &token, &expected, canvas, &prefs.device, &inner, &ctx);
                inner.socket.lock().unwrap().take();
                {
                    let mut view = inner.state.lock().unwrap();
                    view.clear();
                    view.status = result.err().map_or_else(String::new, |e| {
                        if inner.policy.reconnect {
                            format!("监听中断，正在重连：{e}")
                        } else {
                            format!("节目监听已停止，请检查设备后重新开启。{e}")
                        }
                    });
                }
                if !inner.policy.reconnect {
                    inner.running.store(false, Ordering::Release);
                    ctx.request_repaint();
                    return;
                }
                ctx.request_repaint();
                for _ in 0..20 {
                    if !inner.running.load(Ordering::Acquire) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        });
        Self {
            session,
            canvas,
            control,
        }
    }
}
impl Drop for Live {
    fn drop(&mut self) {
        self.control.running.store(false, Ordering::Release);
        self.control.gain.store(0, Ordering::Release);
        if let Some(s) = self.control.socket.lock().unwrap().as_ref() {
            let _ = s.shutdown(Shutdown::Both);
        }
    }
}
fn conflicts_with_loopback(header: &Value, device: &str) -> bool {
    header["loopback"]
        .as_str()
        .is_some_and(|id| id.eq_ignore_ascii_case(device))
}
#[test]
fn monitor_must_not_play_into_its_own_system_input() {
    let header = json!({"loopback":"render-A"});
    assert!(conflicts_with_loopback(&header, "RENDER-a"));
    assert!(!conflicts_with_loopback(&header, "render-B"));
    assert!(!conflicts_with_loopback(&json!({}), "render-A"));
}
fn check_age(captured_ms: u64) -> Result<()> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
    if now.checked_sub(captured_ms).is_none_or(|age| age > 240) {
        return Err("监听数据已过期".into());
    }
    Ok(())
}
fn play(
    addr: SocketAddr,
    token: &str,
    session: &str,
    canvas: Canvas,
    device: &str,
    c: &Control,
    ctx: &egui::Context,
) -> Result<()> {
    if !addr.ip().is_loopback() {
        return Err("监听仅连接本机媒体进程".into());
    }
    if !c.running.load(Ordering::Acquire) {
        return Ok(());
    }
    // A cold output can take longer than the lifetime of a monitor block.
    // Open the operator-selected device before asking for live samples.
    // Never write to it before validating the session, format and loopback.
    let mut sink = (c.policy.open)(device)?;
    if !c.running.load(Ordering::Acquire) {
        return Ok(());
    }
    let mut socket = TcpStream::connect_timeout(&addr, Duration::from_millis(500))?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(Duration::from_millis(650)))?;
    socket.set_write_timeout(Some(Duration::from_millis(500)))?;
    *c.socket.lock().unwrap() = Some(socket.try_clone()?);
    let mut command =
        json!({"command":"monitor_feed","canvas":canvas,"session_id":session,"token":token});
    if c.policy.tap != Tap::Monitor {
        command["tap"] = json!(c.policy.tap);
    }
    writeln!(socket, "{command}")?;
    let mut input = BufReader::new(socket);
    let mut header = String::new();
    (&mut input).take(2048).read_line(&mut header)?;
    let h: Value = serde_json::from_str(&header)?;
    let returned = match h.get("tap") {
        Some(v) => serde_json::from_value::<Tap>(v.clone()).ok(),
        None => Some(Tap::Monitor),
    };
    if !header.ends_with('\n')
        || returned != Some(c.policy.tap)
        || h["monitor"] != VERSION
        || h["session_id"] != session
        || h["canvas"] != canvas.key()
        || h["rate"] != RATE
        || h["block_samples"] != SAMPLES
        || h.get("loopback")
            .is_none_or(|value| !value.is_null() && !value.is_string())
    {
        return Err("媒体进程未提供本场监听".into());
    }
    if !c.running.load(Ordering::Acquire) {
        return Ok(());
    }
    if conflicts_with_loopback(&h, sink.id()) {
        return Err("该设备正在采集系统声音，请选择其他监听设备以免回声".into());
    }
    c.state.lock().unwrap().connections += 1;
    let mut check = Instant::now();
    let mut muted = c.gain.load(Ordering::Acquire) == 0;
    let mut resumed = c.resume_after_ms.load(Ordering::Acquire);
    while c.running.load(Ordering::Acquire) {
        let block = Block::read(&mut input)?;
        if !c.running.load(Ordering::Acquire) {
            break;
        }
        check_age(block.captured_ms)?;
        if device.is_empty()
            && (!c.policy.reconnect || check.elapsed() > Duration::from_millis(400))
        {
            if !sink.still_default()? {
                return Err("默认播放设备已切换".into());
            }
            check = Instant::now();
        }
        let image = if block.jpeg.is_empty() {
            None
        } else {
            Some(Arc::new(
                crate::viewing::thumbnail_bytes(&block.jpeg, canvas).ok_or("监听画面格式无效")?,
            ))
        };
        let input_peak = block
            .pcm
            .iter()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap_or(0);
        let gain = c.gain_for(block.captured_ms);
        let boundary = c.resume_after_ms.load(Ordering::Acquire);
        let flush = muted != (gain == 0) || resumed != boundary;
        resumed = boundary;
        if flush {
            sink.reset()?;
            muted = gain == 0;
        }
        if !c.running.load(Ordering::Acquire) {
            break;
        }
        // Device queries, reset or JPEG decoding may themselves have stalled.
        check_age(block.captured_ms)?;
        let (reset, output_peak, sample) = sink.write(block.sample, &block.pcm, gain)?;
        {
            let mut view = c.state.lock().unwrap();
            if reset || flush {
                view.clear();
                view.resets += 1;
            }
            if let Some(img) = image {
                if view.pictures.len() == 8 {
                    view.pictures.pop_front();
                }
                view.pictures.push_back((block.sample, img));
            }
            view.clock = sample.map(|s| (Instant::now(), s, block.sample + SAMPLES as u64));
            let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
            view.lag_ms = sample.map(|s| {
                now.saturating_sub(block.captured_ms)
                    + block.sample.saturating_sub(s) * 1000 / u64::from(RATE)
            });
            view.status.clear();
            view.label.clear();
            view.label.push_str(sink.label());
            view.input_peak = input_peak;
            view.output_peak = output_peak;
        }
        ctx.request_repaint();
    }
    Ok(())
}
type Devices = Vec<(String, String)>;
pub struct Settings {
    pub prefs: Prefs,
    devices: Devices,
    reading: Option<mpsc::Receiver<std::result::Result<Devices, String>>>,
    scanned: bool,
    error: String,
}
impl Settings {
    pub fn new(prefs: Prefs) -> Self {
        Self {
            prefs,
            devices: vec![],
            reading: None,
            scanned: false,
            error: String::new(),
        }
    }
    fn scan(&mut self, ctx: egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.reading = Some(rx);
        self.scanned = true;
        std::thread::spawn(move || {
            let _ = tx.send(device::outputs().map_err(|e| e.to_string()));
            ctx.request_repaint();
        });
    }
    fn choose_output(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.reading {
            match rx.try_recv() {
                Ok(Ok(devices)) => {
                    self.devices = devices;
                    self.error.clear();
                    self.reading = None;
                }
                Ok(Err(e)) => {
                    self.devices.clear();
                    self.error = e;
                    self.reading = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.devices.clear();
                    self.error = "读取播放设备的任务中断，请重试".into();
                    self.reading = None;
                }
            }
        }

        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_label("监听设备")
                .selected_text(if self.prefs.device.is_empty() {
                    "系统默认输出"
                } else {
                    &self.prefs.label
                })
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.prefs.device.is_empty(), "系统默认输出")
                        .clicked()
                    {
                        self.prefs.device.clear();
                        self.prefs.label.clear();
                    }
                    for (id, name) in &self.devices {
                        if ui
                            .selectable_label(self.prefs.device == *id, name)
                            .clicked()
                        {
                            self.prefs.device = id.clone();
                            self.prefs.label = name.clone();
                        }
                    }
                });
            if ui
                .add_enabled(self.reading.is_none(), egui::Button::new("刷新播放设备"))
                .clicked()
            {
                self.scan(ui.ctx().clone());
            }
        });
    }
    fn controls(&mut self, ui: &mut egui::Ui) {
        if !self.scanned {
            self.scan(ui.ctx().clone());
        }
        self.choose_output(ui);
        if self.reading.is_none()
            && self.error.is_empty()
            && !self.prefs.device.is_empty()
            && !self.devices.iter().any(|(id, _)| id == &self.prefs.device)
        {
            ui.weak("未找到所选播放设备。请刷新列表或重新选择，程序不会自动改用其他设备。");
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Slider::new(&mut self.prefs.volume, 0..=100).text("监听音量 %"));
            ui.checkbox(&mut self.prefs.muted, "监听静音");
        });
    }
    #[cfg(windows)]
    pub fn show(&mut self, ui: &mut egui::Ui, store: &RoomStore) -> bool {
        let old = self.prefs.clone();
        self.controls(ui);
        if old != self.prefs
            && let Err(e) = store.save_monitor(&self.prefs)
        {
            self.error = format!("监听偏好保存失败：{e}");
        }
        if !self.error.is_empty() {
            ui.label(&self.error);
        }
        self.prefs != old
    }
}
#[cfg(windows)]
pub struct Panel {
    asking: bool,
    addr: SocketAddr,
    token: String,
    live: Option<Live>,
    selector: Selector,
    texture: Option<(u64, egui::TextureHandle)>,
}
#[cfg(windows)]
impl Panel {
    pub fn new(addr: SocketAddr, token: String) -> Self {
        Self {
            asking: false,
            addr,
            token,
            live: None,
            selector: Default::default(),
            texture: None,
        }
    }
    pub fn stop(&mut self) {
        self.live = None;
        self.texture = None;
    }
    pub fn active(&self) -> bool {
        self.live.is_some()
    }
    pub fn select_source(
        &mut self,
        ui: &mut egui::Ui,
        session: &str,
        canvas: Canvas,
        stream: bool,
        recording: Option<Tap>,
    ) {
        if self.selector.show(ui, session, canvas, stream, recording) {
            self.stop();
        }
        if let Some(live) = &self.live
            && !live.control.running.load(Ordering::Acquire)
        {
            ui.weak(live.control.state.lock().unwrap().status.clone());
            self.stop();
        }
    }
    pub fn question(&mut self, active: bool, settings: &Settings) {
        self.asking = active;
        if let Some(live) = &self.live {
            live.control
                .volume(if active { 0 } else { settings.prefs.gain() });
        }
    }
    pub fn needs_snapshot(&self) -> bool {
        self.live
            .as_ref()
            .is_none_or(|live| live.control.state.lock().unwrap().picture().is_none())
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        store: &RoomStore,
        settings: &mut Settings,
        session: &str,
        canvas: Canvas,
        scene: &serde_json::Value,
    ) -> bool {
        let old_device = settings.prefs.device.clone();
        settings.show(ui, store);
        let mut restart = false;
        if let Some(live) = &self.live {
            if live.session != session {
                self.stop();
            } else if live.canvas != canvas || old_device != settings.prefs.device {
                restart = self.selector.tap == Tap::Monitor;
                self.stop();
            } else {
                live.control.volume(if self.asking {
                    0
                } else {
                    settings.prefs.gain()
                });
            }
        }
        if self.active() {
            if ui.button("关闭节目监听").clicked() {
                self.stop();
            }
        } else if restart || ui.button("开启节目监听").clicked() {
            self.live = Some(Live::start(
                self.addr,
                self.token.clone(),
                session.into(),
                canvas,
                Prefs {
                    muted: self.asking || settings.prefs.muted,
                    ..settings.prefs.clone()
                },
                ui.ctx().clone(),
                Policy {
                    tap: self.selector.tap,
                    reconnect: self.selector.tap == Tap::Monitor,
                    open: native_output,
                },
            ));
        }
        let Some(live) = &self.live else {
            return false;
        };
        let state = live.control.state.lock().unwrap();
        if let Some(sample) = state.sample() {
            ui.label(format!(
                "{} · 监听时间 {:.2} 秒",
                state.label,
                sample as f64 / f64::from(RATE)
            ));
            let db = if state.output_peak == 0 {
                "静音".into()
            } else {
                format!(
                    "{:.1} dBFS",
                    20. * (f64::from(state.output_peak) / 32768.).log10()
                )
            };
            ui.label(format!("监听电平 {db}"));
            if state.connections > 1 || state.resets > 0 {
                ui.label(format!(
                    "监听重连 {} 次 · 重新对时 {} 次",
                    state.connections.saturating_sub(1),
                    state.resets
                ));
            }
        } else {
            ui.label(if state.status.is_empty() {
                "等待监听设备时钟"
            } else {
                &state.status
            });
        }
        if let Some((stamp, img)) = state
            .picture()
            .filter(|(at, _)| crate::production::curtain::accepts_picture(scene, *at))
        {
            if let Some((old, tex)) = &mut self.texture {
                if *old != stamp {
                    tex.set(img, egui::TextureOptions::LINEAR);
                    *old = stamp;
                }
            } else {
                self.texture = Some((
                    stamp,
                    ui.ctx().load_texture(
                        "local-clocked-preview",
                        img,
                        egui::TextureOptions::LINEAR,
                    ),
                ));
            }
        } else {
            self.texture = None;
        }
        if let Some((_, tex)) = &self.texture {
            crate::viewing::programme_texture(ui, tex);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(20));
        self.texture.is_some()
    }
}

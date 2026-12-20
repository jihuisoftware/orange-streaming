//! Playback of the authenticated, session-bound programme on the operator's output device.
pub(crate) mod device;
#[cfg(test)]
mod tests;
use crate::room::RoomStore;
use eframe::egui;
use orange_program::{
    canvas::Canvas,
    monitor_feed::{Block, RATE, SAMPLES, VERSION},
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    error::Error,
    io::{BufRead, BufReader, Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc,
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
}
impl Playback {
    fn clear(&mut self) {
        self.clock = None;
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
            (sample + (age.as_micros() * u128::from(RATE) / 1_000_000) as u64)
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
struct Control {
    running: AtomicBool,
    gain: AtomicU8,
    socket: Mutex<Option<TcpStream>>,
    state: Mutex<Playback>,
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
    ) -> Self {
        let control = Arc::new(Control {
            running: true.into(),
            gain: prefs.gain().into(),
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
                    view.status = result
                        .err()
                        .map_or_else(String::new, |e| format!("监听中断，正在重连：{e}"));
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
    let mut socket = TcpStream::connect_timeout(&addr, Duration::from_millis(500))?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(Duration::from_millis(650)))?;
    socket.set_write_timeout(Some(Duration::from_millis(500)))?;
    *c.socket.lock().unwrap() = Some(socket.try_clone()?);
    writeln!(
        socket,
        "{}",
        json!({"command":"monitor_feed","canvas":canvas,"session_id":session,"token":token})
    )?;
    let mut input = BufReader::new(socket);
    let mut header = String::new();
    (&mut input).take(2048).read_line(&mut header)?;
    let h: Value = serde_json::from_str(&header)?;
    if !header.ends_with('\n')
        || h["monitor"] != VERSION
        || h["session_id"] != session
        || h["canvas"] != canvas.key()
        || h["rate"] != RATE
        || h["block_samples"] != SAMPLES
    {
        return Err("媒体进程未提供本场监听".into());
    }
    let mut sink = device::Sink::open(device)?;
    if conflicts_with_loopback(&h, &sink.id) {
        return Err("该设备正在采集系统声音，请选择其他监听设备以免回声".into());
    }
    c.state.lock().unwrap().connections += 1;
    let mut check = Instant::now();
    while c.running.load(Ordering::Acquire) {
        let block = Block::read(&mut input)?;
        if !c.running.load(Ordering::Acquire) {
            break;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
        if now
            .checked_sub(block.captured_ms)
            .is_none_or(|age| age > 240)
        {
            // Reconnect at the live edge after a stall; do not replay buffered speech.
            return Err("监听数据已过期".into());
        }
        if device.is_empty() && check.elapsed() > Duration::from_secs(1) {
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
        let (reset, output_peak) =
            sink.write(block.sample, &block.pcm, c.gain.load(Ordering::Acquire))?;
        let sample = sink.playing_sample()?;
        {
            let mut view = c.state.lock().unwrap();
            if reset {
                view.clear();
                view.resets += 1;
            }
            if let Some(img) = image {
                if view.pictures.len() == 8 {
                    view.pictures.pop_front();
                }
                view.pictures.push_back((block.sample, img));
            }
            view.clock = sample.map(|s| (Instant::now(), s, sink.next));
            view.status.clear();
            view.label.clone_from(&sink.label);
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
    pub fn show(&mut self, ui: &mut egui::Ui, store: &RoomStore) -> bool {
        if let Some(rx) = &self.reading
            && let Ok(result) = rx.try_recv()
        {
            self.reading = None;
            match result {
                Ok(devices) => {
                    self.devices = devices;
                    self.error.clear();
                }
                Err(e) => self.error = e,
            }
        }
        if !self.scanned {
            self.scan(ui.ctx().clone());
        }
        let old = self.prefs.clone();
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
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Slider::new(&mut self.prefs.volume, 0..=100).text("监听音量 %"));
            ui.checkbox(&mut self.prefs.muted, "监听静音");
        });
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
pub struct Panel {
    addr: SocketAddr,
    token: String,
    live: Option<Live>,
    texture: Option<(u64, egui::TextureHandle)>,
}
impl Panel {
    pub fn new(addr: SocketAddr, token: String) -> Self {
        Self {
            addr,
            token,
            live: None,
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
    ) -> bool {
        let old_device = settings.prefs.device.clone();
        settings.show(ui, store);
        let mut restart = false;
        if let Some(live) = &self.live {
            if live.session != session {
                self.stop();
            } else if live.canvas != canvas || old_device != settings.prefs.device {
                restart = true;
                self.stop();
            } else {
                live.control
                    .gain
                    .store(settings.prefs.gain(), Ordering::Release);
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
                settings.prefs.clone(),
                ui.ctx().clone(),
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
        if let Some((stamp, img)) = state.picture() {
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

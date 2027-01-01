//! Local review has no connection to a room, media worker or programme bus.
//! Keep native codecs and the optional playback device on one dedicated thread.
mod alignment;
mod highlight;
mod live;
pub(super) use live::Replay;
#[cfg(test)]
pub(crate) mod tests;
use crate::listening::device::Sink;
use eframe::egui;
use orange_capture::player::{Review, SyncWindow};
use orange_program::monitor_feed::{RATE, SAMPLES};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const STEP: u64 = SAMPLES as u64;
const SECOND: u64 = RATE as u64;
type Result<T> = std::result::Result<T, &'static str>;

// The UI and the decoder have different cadences. Retain the peaks of
// presented blocks for 200 ms of media time so a repaint cannot erase a
// short pulse by consuming a subsequent silent block in the same frame.
#[derive(Default)]
struct Peaks(VecDeque<(u64, u16)>);
impl Peaks {
    fn present(&mut self, at: u64, peak: u16) {
        self.0.push_back((at, peak));
    }
    fn recent(&mut self, played: u64) -> u16 {
        while self
            .0
            .front()
            .is_some_and(|&(at, _)| played.saturating_sub(at) >= SECOND / 5)
        {
            self.0.pop_front();
        }
        self.0.iter().map(|&(_, peak)| peak).max().unwrap_or(0)
    }
}

#[derive(Clone, Copy, Default)]
struct Request {
    at: u64,
    inspect: bool,
    paused: bool,
    sound: bool,
    generation: u64,
}

#[derive(Clone, Default)]
struct Screen {
    revision: Option<orange_program::recording::recovery::clip::Revision>,
    at: u64,
    window: Option<Arc<SyncWindow>>,
    duration: u64,
    image: Option<Arc<image::RgbaImage>>,
    peak: u16,
    ended: bool,
    error: Option<&'static str>,
    generation: u64,
}

struct Job {
    path: PathBuf,
    expected_bytes: Option<u64>,
    replay: Option<live::Guard>,
    ctx: egui::Context,
    state: Arc<Mutex<Screen>>,
    gain: Arc<AtomicU8>,
    commands: mpsc::Receiver<Request>,
}

impl Job {
    fn publish(&self, frame: &Screen) {
        let mut state = self.state.lock().unwrap();
        if state.generation == frame.generation {
            *state = frame.clone();
            self.ctx.request_repaint();
        }
    }

    fn run(mut self) {
        while let Ok(mut request) = self.commands.recv() {
            // Coalesce scrubs that arrived while opening a native reader.
            while let Ok(new) = self.commands.try_recv() {
                request = new;
            }
            if !self.current(request) {
                continue;
            }
            if let Err(reason) = self.play(request) {
                self.publish(&Screen {
                    at: request.at,
                    generation: request.generation,
                    error: Some(reason),
                    ..Default::default()
                });
            }
        }
    }

    fn current(&self, request: Request) -> bool {
        self.state.lock().unwrap().generation == request.generation
    }

    fn play(&mut self, request: Request) -> Result<()> {
        if let Some(guard) = &mut self.replay {
            guard.check(&self.path, request.sound)?;
        }
        if let Some(bytes) = self.expected_bytes
            && std::fs::metadata(&self.path).map(|m| m.len()).ok() != Some(bytes)
        {
            return Err("对应的录像已移动或大小发生变化，请重新核对文件");
        }
        if request.inspect {
            // No audio device or programme connection is needed for frame review.
            let revision = orange_program::recording::recovery::clip::Revision::read(&self.path)
                .map_err(|_| "无法确认录像版本")?;
            let clip = SyncWindow::open(&self.path, request.at, || self.current(request))?;
            if orange_program::recording::recovery::clip::Revision::read(&self.path).ok()
                != Some(revision)
            {
                return Err("录像已变化，请重新打开");
            }
            if let Some(guard) = &mut self.replay {
                guard.check(&self.path, request.sound)?;
            }
            self.publish(&Screen {
                at: request.at,
                duration: clip.duration,
                revision: Some(revision),
                window: Some(Arc::new(clip)),
                generation: request.generation,
                ..Default::default()
            });
            return Ok(());
        }
        let mut source = Review::open(&self.path, request.at)?;
        if let Some(guard) = &mut self.replay {
            guard.check(&self.path, request.sound)?;
        }
        let mut frame = Screen {
            at: request.at,
            duration: source.duration_samples(),
            revision: orange_program::recording::recovery::clip::Revision::read(&self.path).ok(),
            generation: request.generation,
            ..Default::default()
        };
        if !self.current(request) {
            return Ok(());
        }
        if request.paused {
            for _ in 0..25 {
                if !self.current(request) {
                    return Ok(());
                }
                let Some(block) = source.read()? else { break };
                frame.image = block.image;
                if frame.image.is_some() {
                    break;
                }
            }
            self.publish(&frame);
            return Ok(());
        }
        let mut sink = if request.sound {
            Some(Sink::open("").map_err(|_| "无法打开默认播放设备，请检查耳机或改用静音回放")?)
        } else {
            None
        };
        let mut pictures = VecDeque::with_capacity(4);
        let mut peaks = Peaks::default();
        let mut next = request.at;
        let mut last_progress = Instant::now();
        let mut last_default = last_progress;
        let mut anchor = None;
        let mut audio_origin = request.at;
        let mut last_published = None;
        let mut reset_at = None;
        loop {
            if !self.current(request) {
                return Ok(());
            }
            let now = Instant::now();
            let played = if let Some(sink) = &sink {
                if now.duration_since(last_default) >= Duration::from_millis(300) {
                    if !sink.still_default().unwrap_or(false) {
                        return Err("默认播放设备已变化，请检查后再播放");
                    }
                    last_default = now;
                }
                sink.playing_sample()
                    .map_err(|_| "无法读取播放设备时钟")?
                    .unwrap_or(audio_origin)
            } else {
                let elapsed = anchor.map_or(Duration::ZERO, |start| now.duration_since(start));
                request.at + (elapsed.as_micros() * u128::from(RATE) / 1_000_000) as u64
            }
            .min(next)
            .min(frame.duration);
            if played > frame.at {
                last_progress = now;
            }
            if now.duration_since(last_progress) > Duration::from_secs(3) {
                return Err("播放设备长时间没有进度，请重试或静音回放");
            }
            while pictures.front().is_some_and(|(at, _, _)| *at <= played) {
                let (at, image, peak) = pictures.pop_front().unwrap();
                frame.image = image;
                peaks.present(at, peak);
            }
            frame.peak = peaks.recent(played);
            frame.at = played;
            frame.ended = played >= frame.duration;
            if frame.ended
                || last_published.is_none_or(|prev| played.saturating_sub(prev) >= STEP / 2)
            {
                self.publish(&frame);
                last_published = Some(played);
            }
            if frame.ended {
                return Ok(());
            }
            // Both native sinks start after two blocks. Pad a sub-40ms
            // last range with silence, never with the start of the file.
            if next <= played + STEP
                && (next < frame.duration || (sink.is_some() && next < audio_origin + 2 * STEP))
            {
                let (image, pcm) = match source.read()? {
                    Some(block) => (block.image, block.pcm),
                    None => (frame.image.clone(), [0; SAMPLES]),
                };
                if !self.current(request) {
                    return Ok(());
                }
                let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
                if let Some(sink) = &mut sink {
                    let gain = self.gain.load(Ordering::Acquire).min(100);
                    let (reset, _) = sink
                        .write(next, &pcm, gain)
                        .map_err(|_| "播放设备写入失败，请改用静音回放")?;
                    if reset {
                        // A device underrun invalidates queued pictures and its
                        // previous clock origin. Prime the new queue twice.
                        if reset_at
                            .is_some_and(|prev| now.duration_since(prev) < Duration::from_secs(1))
                        {
                            return Err("回放声音多次中断，请检查负载或改用静音回放");
                        }
                        reset_at = Some(now);
                        audio_origin = next;
                        pictures.clear();
                        peaks = Peaks::default();
                    }
                }
                anchor.get_or_insert_with(Instant::now);
                pictures.push_back((next, image, peak));
                next += STEP;
            } else {
                std::thread::sleep(Duration::from_millis(8));
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Archive { allow_sound: bool },
    LiveReplay(Option<u32>),
}

struct Player {
    path: PathBuf,
    commands: mpsc::Sender<Request>,
    state: Arc<Mutex<Screen>>,
    gain: Arc<AtomicU8>,
    request: Request,
    texture: Option<(Arc<image::RgbaImage>, egui::TextureHandle)>,
    drag: Option<u64>,
    alignment: alignment::Panel,
    highlight: highlight::Panel,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.state.lock().unwrap().generation = u64::MAX;
    }
}
impl Player {
    fn new(path: PathBuf, ctx: egui::Context, inspect_at: Option<u64>) -> Result<Self> {
        Self::start(path, ctx, inspect_at.map(|at| (at, None)), None, None)
    }
    fn start(
        path: PathBuf,
        ctx: egui::Context,
        inspection: Option<(u64, Option<u64>)>,
        focus: Option<super::marks::Focus>,
        replay: Option<live::Guard>,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let state = Arc::<Mutex<Screen>>::default();
        let gain = Arc::new(AtomicU8::new(35));
        let job = Job {
            expected_bytes: focus
                .map(|f| f.bytes)
                .or_else(|| inspection.and_then(|(_, bytes)| bytes)),
            replay,
            ctx,
            path: path.clone(),
            commands: rx,
            state: state.clone(),
            gain: gain.clone(),
        };
        std::thread::Builder::new()
            .name("recording-review".into())
            .spawn(move || job.run())
            .map_err(|_| "无法启动录像回放")?;
        let mut player = Self {
            path,
            commands: tx,
            state,
            gain,
            request: Request::default(),
            texture: None,
            drag: None,
            alignment: Default::default(),
            highlight: Default::default(),
        };
        if let Some(mark) = focus {
            player.highlight.focus = Some(mark);
            player.change(mark.at_ms.saturating_mul(48), true, false);
        } else if let Some((at, _)) = inspection {
            player.inspect(at);
        } else {
            player.change(0, false, false);
        }
        Ok(player)
    }

    fn change(&mut self, at: u64, paused: bool, sound: bool) {
        self.submit(Request {
            at,
            paused,
            sound,
            ..Default::default()
        });
    }

    fn inspect(&mut self, at: u64) {
        self.submit(Request {
            at,
            inspect: true,
            paused: true,
            ..Default::default()
        });
    }

    fn submit(&mut self, mut request: Request) {
        request.generation = self.request.generation + 1;
        self.request = request;
        let at = request.at;
        self.drag = None;
        self.alignment.close_still();
        self.texture = None;
        *self.state.lock().unwrap() = Screen {
            at,
            generation: self.request.generation,
            ..Default::default()
        };
        if self.commands.send(self.request).is_err() {
            self.state.lock().unwrap().error = Some("回放线程已停止，请关闭后重试");
        }
    }
    fn show(&mut self, ui: &mut egui::Ui, allow_sound: bool) {
        self.controls(ui, View::Archive { allow_sound });
    }

    // Live replay shares the decoder and waveform inspector, but exposes
    // only offers silent local highlights while recording.
    fn controls(&mut self, ui: &mut egui::Ui, view: View) {
        let allow_sound = matches!(view, View::Archive { allow_sound: true });
        let frame = self.state.lock().unwrap().clone();
        if !allow_sound && self.request.sound {
            self.change(frame.at.min(frame.duration.saturating_sub(1)), true, false);
            return;
        }
        if self.request.inspect {
            self.alignment_ui(ui, &frame, matches!(view, View::Archive { .. }));
            return;
        }
        if let Some(reason) = frame.error {
            self.highlight.stop_preview();
            ui.colored_label(ui.visuals().error_fg_color, reason);
            if ui.button("从头静音重试").clicked() {
                self.change(0, false, false);
            }
            return;
        }
        if frame.duration == 0 {
            ui.spinner();
            ui.label("正在读取录像…");
            return;
        }
        if self.highlight.previewing() {
            if let Some(at) = self.highlight.preview(ui, &frame) {
                self.change(at, true, false);
            } else if self.highlight.previewing() {
                self.paint_image(ui, frame.image);
            }
            return;
        }
        let last = frame.duration.saturating_sub(1);
        let paused = self.request.paused || frame.ended;
        let mut sound = self.request.sound;
        let mut change = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if frame.ended {
                    "重新播放"
                } else if paused {
                    "继续"
                } else {
                    "暂停"
                })
                .clicked()
            {
                change = Some((if frame.ended { 0 } else { frame.at }, !paused));
            }
            if ui.button("回退 5 秒").clicked() {
                change = Some((frame.at.saturating_sub(5 * SECOND), paused));
            }
            if ui.button("前进 5 秒").clicked() {
                change = Some(((frame.at + 5 * SECOND).min(last), paused));
            }
            ui.label(format!(
                "{} / {}",
                clock(self.drag.unwrap_or(frame.at)),
                clock(frame.duration)
            ));
        });
        let mut position = self.drag.unwrap_or(frame.at).min(last);
        ui.spacing_mut().slider_width = ui.available_width().max(100.);
        let slider = ui.add(egui::Slider::new(&mut position, 0..=last).show_value(false));
        self.highlight
            .draw_selection(ui, slider.rect, frame.duration);
        if slider.dragged() {
            self.drag = Some(position);
        } else if slider.drag_stopped() || slider.changed() {
            change = Some((position, paused));
        }
        ui.horizontal_wrapped(|ui| {
            if matches!(view, View::Archive { .. })
                && ui
                    .add_enabled(allow_sound, egui::Checkbox::new(&mut sound, "播放声音"))
                    .changed()
            {
                change = Some((frame.at.min(last), paused));
            }
            if sound {
                let mut gain = self.gain.load(Ordering::Relaxed);
                ui.spacing_mut().slider_width = 100.;
                if ui
                    .add(egui::Slider::new(&mut gain, 0..=100).suffix("%"))
                    .changed()
                {
                    self.gain.store(gain, Ordering::Release);
                }
            }
            ui.weak(format!("原声峰值 {:.0}%", f32::from(frame.peak) / 327.68))
                .on_hover_text("最近 200 毫秒的原声峰值，不受本机回放音量影响");
        });
        if allow_sound {
            ui.weak("只在本机默认设备播放。其他房间如正采集系统声音，请保持静音。");
        } else {
            ui.weak("本房间正在输出，仅可静音回放。");
        }
        if ui
            .button("逐帧对齐音画")
            .on_hover_text("静音查看附近两秒的画面和波形，标记拍手等同步事件")
            .clicked()
        {
            self.inspect(frame.at.min(last));
            return;
        }
        if let Some((at, paused)) = change {
            self.change(at, paused, sound);
            return;
        }
        if let Some(at) = self.highlight.show(ui, &self.path, &frame, view) {
            self.change(at.min(last), !self.highlight.previewing(), false);
            return;
        }
        self.paint_image(ui, frame.image);
    }

    fn paint_image(&mut self, ui: &mut egui::Ui, image: Option<Arc<image::RgbaImage>>) {
        if let Some(image) = image {
            if self
                .texture
                .as_ref()
                .is_none_or(|(src, _)| !Arc::ptr_eq(src, &image))
            {
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    image.as_raw(),
                );
                if let Some((src, texture)) = &mut self.texture {
                    texture.set(color, egui::TextureOptions::LINEAR);
                    *src = image;
                } else {
                    self.texture = Some((
                        image,
                        ui.ctx().load_texture(
                            "recording-review",
                            color,
                            egui::TextureOptions::LINEAR,
                        ),
                    ));
                }
            }
            let texture = &self.texture.as_ref().unwrap().1;
            let size = texture.size_vec2();
            let scale = (ui.available_width() / size.x)
                .min(320. / size.y)
                .clamp(0.01, 1.);
            ui.vertical_centered(|ui| {
                ui.image((texture.id(), size * scale));
            });
        } else {
            ui.weak("当前时间没有可显示的画面");
        }
    }
}

pub(super) fn clock(at: u64) -> String {
    let ms = at / 48;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

#[derive(Default)]
pub(super) struct Panel {
    player: Option<Player>,
    error: Option<&'static str>,
}

impl Panel {
    pub(super) fn control(&mut self, ui: &mut egui::Ui, path: &Path) {
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
            && ui.small_button("回放录像").clicked()
        {
            self.open(ui.ctx(), path, None);
        }
    }
    pub(super) fn open(&mut self, ctx: &egui::Context, path: &Path, inspect_at: Option<u64>) {
        self.player = None;
        self.error = None;
        match Player::new(path.into(), ctx.clone(), inspect_at) {
            Ok(p) => self.player = Some(p),
            Err(e) => self.error = Some(e),
        }
    }
    pub(super) fn inspect_segment(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        sample: u64,
        bytes: u64,
    ) {
        *self = Self::default();
        let inspection = Some((sample, Some(bytes)));
        match Player::start(path.into(), ctx.clone(), inspection, None, None) {
            Ok(player) => self.player = Some(player),
            Err(e) => self.error = Some(e),
        }
    }

    pub(super) fn open_mark(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        focus: super::marks::Focus,
    ) {
        *self = Self::default();
        match Player::start(path.into(), ctx.clone(), None, Some(focus), None) {
            Ok(p) => self.player = Some(p),
            Err(e) => self.error = Some(e),
        }
    }
    pub(super) fn window(&mut self, ctx: &egui::Context, allow_sound: bool) {
        if self.player.is_none() && self.error.is_none() {
            return;
        }
        let mut open = true;
        egui::Window::new("录像回放")
            .id(egui::Id::new("recording-review"))
            .open(&mut open)
            .collapsible(false)
            .default_width(550.)
            .vscroll(true)
            .show(ctx, |ui| {
                if let Some(p) = &mut self.player {
                    ui.label(p.path.file_name().unwrap_or_default().to_string_lossy());
                    p.show(ui, allow_sound);
                } else if let Some(e) = self.error {
                    ui.label(e);
                }
            });
        if !open {
            *self = Self::default();
        } else if let Some(path) = self.player.as_mut().and_then(|p| p.highlight.replay.take()) {
            self.open(ctx, &path, None);
        }
    }
}

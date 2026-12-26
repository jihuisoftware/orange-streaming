//! Optional audition of the independent draft. Never open a device on import,
//! on startup, or in the live desk. The renderer never waits on a device call.
mod desk;
mod trial;
#[cfg(any(windows, target_os = "macos"))]
use crate::listening::device::Sink;
use eframe::egui;
use orange_capture::player::Players;
use orange_program::{
    monitor_feed::SAMPLES,
    scene::{Scene, capture::Frames, media::Clip},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const STEP: u64 = SAMPLES as u64;
const AGE: Duration = Duration::from_millis(120);

struct Packet {
    sample: u64,
    pcm: [i16; SAMPLES],
    at: Instant,
    epoch: u64,
    gain: u8,
}
struct Output {
    tx: mpsc::SyncSender<Packet>,
    epoch: Arc<AtomicU64>,
    error: mpsc::Receiver<String>,
}
impl Drop for Output {
    fn drop(&mut self) {
        self.invalidate();
    }
}
impl Output {
    fn invalidate(&self) {
        self.epoch.fetch_add(1, Ordering::Release);
    }
    fn send(&self, sample: u64, pcm: [i16; SAMPLES], gain: u8) {
        let packet = Packet {
            sample,
            pcm,
            at: Instant::now(),
            epoch: self.epoch.load(Ordering::Acquire),
            gain,
        };
        if self.tx.try_send(packet).is_err() {
            self.invalidate();
        }
    }
    fn open(ctx: egui::Context, loopback: Option<String>) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel(3);
        let (notice, error) = mpsc::channel();
        let epoch = Arc::new(AtomicU64::new(0));
        let current = epoch.clone();
        std::thread::Builder::new()
            .name("studio-audition".into())
            .spawn(move || {
                if let Err(e) = play(rx, &current, loopback.as_deref()) {
                    let _ = notice.send(e.to_string());
                    ctx.request_repaint();
                }
            })?;
        Ok(Self { tx, epoch, error })
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn play(_: mpsc::Receiver<Packet>, _: &AtomicU64, _: Option<&str>) -> Result<()> {
    Err("此系统暂不支持试听".into())
}
#[cfg(any(windows, target_os = "macos"))]
fn play(rx: mpsc::Receiver<Packet>, epoch: &AtomicU64, loopback: Option<&str>) -> Result<()> {
    let mut device = Sink::open("")?;
    #[cfg(windows)]
    if conflicts(loopback, &device.id) {
        return Err("当前默认输出正在采集系统声音。请换用另一输出设备或先断开系统声音。".into());
    }
    #[cfg(target_os = "macos")]
    let _ = loopback;
    let mut revision = 0;
    let mut checked = Instant::now();
    loop {
        let incoming = rx.recv_timeout(Duration::from_millis(10));
        let current = epoch.load(Ordering::Acquire);
        if current != revision {
            device.reset()?;
            revision = current;
        }
        let packet = match incoming {
            Ok(p) => p,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
        };
        if packet.epoch != current || packet.at.elapsed() > AGE {
            continue;
        }
        if checked.elapsed() >= Duration::from_millis(500) {
            if !device.still_default()? {
                return Err("系统输出已变化，请确认设备后重新试听".into());
            }
            checked = Instant::now();
        }
        if epoch.load(Ordering::Acquire) == packet.epoch {
            device.write(packet.sample, &packet.pcm, packet.gain)?;
        }
    }
}

#[cfg(any(windows, test))]
fn conflicts(loopback: Option<&str>, sink: &str) -> bool {
    loopback.is_some_and(|id| id.eq_ignore_ascii_case(sink))
}

#[derive(Default)]
pub(super) struct Audition {
    desk: desk::Desk,
    on_air: bool,
    output: Option<Output>,
    last: Option<u64>,
    clips: Vec<(u32, Clip)>,
    pictures: Frames,
    error: String,
    gain: Option<u8>,
    peak: u16,
}
impl Audition {
    pub fn device_choices(&self) -> [Option<(String, String)>; 2] {
        self.desk.device_choices()
    }
    pub fn freeze_mix(&self) -> std::result::Result<orange_program::mix::Mix, &'static str> {
        if self.desk.trial.running {
            return Err("请先结束混音试录");
        }
        if self.enabled() {
            return Err("请先停止试听，避免进入节目");
        }
        self.desk.frozen()
    }
    pub fn set_on_air(&mut self, active: bool) {
        if active && self.enabled() {
            self.stop();
        }
        self.on_air = active;
    }
    pub fn enabled(&self) -> bool {
        self.output.is_some()
    }
    pub fn stop(&mut self) {
        self.output = None;
        self.last = None;
        self.clips.clear();
        self.pictures.clear();
        self.peak = 0;
    }
    pub fn disconnect(&mut self) {
        self.stop();
        self.desk.disconnect();
    }
    pub fn active(&self) -> bool {
        self.desk.active() || self.desk.trial.running
    }
    pub fn pending(&self) -> bool {
        self.desk.trial.pending()
    }
    pub fn demo(&mut self) {
        self.stop();
        self.desk.demo();
    }
    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        let enabled = self.enabled();
        if self.desk.toolbar(ui, enabled) {
            self.stop();
        }
    }
    pub fn uses_audio(&self, id: u64) -> bool {
        self.desk.uses_audio(id)
    }
    pub fn desk_controls(
        &mut self,
        ui: &mut egui::Ui,
        clock: u64,
        scene: &Scene,
        scope: Option<&orange_capture::Scope>,
    ) {
        let previous = self.desk.levels;
        if self
            .desk
            .panel(ui, clock, scene.clips().next().is_some(), scope)
        {
            // A device change must disarm any active audition first. Opening
            // playback again validates the new loopback endpoint.
            self.stop();
        }
        if previous != self.desk.levels {
            self.reset();
        }
    }
    pub fn invalidate_seek(&mut self, layer: u32) {
        // A repaint on the same tick must not restore the pre-seek texture.
        self.pictures.remove(&layer);
        self.reset();
    }
    pub fn reset(&mut self) {
        if let Some(out) = &self.output {
            out.invalidate();
        }
        self.peak = 0;
    }
    pub fn controls(&mut self, ui: &mut egui::Ui, scene: &Scene) {
        if let Some(out) = &self.output {
            match out.error.try_recv() {
                Ok(reason) => {
                    self.error = reason;
                    self.stop();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = "试听设备已退出".into();
                    self.stop();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let routed = self
            .desk
            .audible(scene.clips().any(|(_, clip)| clip.sends.monitor));
        self.panel(ui, routed && !self.on_air);
    }
    pub(super) fn sync_clips(&mut self, scene: &Scene) {
        let clips: Vec<_> = scene.clips().map(|(id, c)| (id, c.clone())).collect();
        if self.clips != clips {
            self.reset();
            // Replacing or adding a file cannot silently start playing it.
            if self.clips.len() != clips.len()
                || self
                    .clips
                    .iter()
                    .zip(&clips)
                    .any(|((id, c), (other, d))| id != other || c.source_key() != d.source_key())
            {
                self.stop();
            }
            self.clips = clips;
        }
        let routed = self
            .desk
            .audible(self.clips.iter().any(|(_, clip)| clip.sends.monitor));
        if !routed && self.enabled() {
            self.stop();
        }
    }
    fn panel(&mut self, ui: &mut egui::Ui, routed: bool) {
        ui.horizontal_wrapped(|ui| {
            if self.enabled() {
                if ui.button("停止试听").clicked() {
                    self.stop();
                }
            } else if ui
                .add_enabled(
                    routed,
                    egui::Button::new(if self.desk.active() {
                        "试听混音"
                    } else {
                        "试听素材"
                    }),
                )
                .clicked()
            {
                self.error.clear();
                match Output::open(ui.ctx().clone(), self.desk.loopback()) {
                    Ok(output) => {
                        self.output = Some(output);
                        self.desk.flush();
                    }
                    Err(e) => self.error = e.to_string(),
                }
            }
            let gain = self.gain.get_or_insert(40);
            if ui
                .add(
                    egui::Slider::new(gain, 0..=100)
                        .text("试听音量")
                        .suffix("%"),
                )
                .changed()
            {
                self.reset();
            }
            let value = (f32::from(self.peak) / 32768.).min(1.);
            ui.add(
                egui::ProgressBar::new(value)
                    .desired_width(94.)
                    .text(if self.peak == 0 {
                        "静音".into()
                    } else {
                        format!("{:.1} dBFS", 20. * value.log10())
                    }),
            );
        });
        ui.weak(if self.on_air {
            "输出期间关闭草稿试听。当前调音台只影响预览，修改后可应用到节目。"
        } else if self.desk.active() {
            "试听仅播放监听列，使用默认输出。请戴耳机，麦克风与系统声需单独勾选监听。"
        } else if routed {
            "仅试听送入监听的素材，使用系统默认输出。请戴耳机，避免被正在直播的系统声音采集。"
        } else {
            "请在素材属性中勾选「送入监听」。"
        });
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.error);
        }
    }

    pub fn render(&mut self, players: &mut Players, frames: &mut Frames, clock: u64) {
        let tick = clock / STEP;
        if self.last == Some(tick) {
            // The live capture layer map is rebuilt on every egui pass, even
            // if the preview clock did not move. Restore only media textures.
            frames.extend(self.pictures.clone());
            return;
        }
        let start = match self.last {
            Some(last) if tick > last && tick - last <= 3 => last + 1,
            Some(_) => {
                self.reset();
                tick
            }
            None => tick,
        };
        for n in start..=tick {
            let mut buses = [[0; SAMPLES]; 3];
            self.pictures.clear();
            players.sample_outputs(
                n * STEP,
                &mut self.pictures,
                &mut buses,
                None,
                self.desk.levels.effects.media_ms,
            );
            let pcm = self.desk.mix(n, &buses).monitor.pcm;
            self.peak = pcm
                .iter()
                .map(|s| s.unsigned_abs())
                .max()
                .unwrap_or_default();
            if let Some(output) = &self.output {
                output.send(n * STEP, pcm, self.gain.unwrap_or(40));
            }
        }
        frames.extend(self.pictures.clone());
        self.last = Some(tick);
    }
}
#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;
    use orange_program::scene::{ImageStore, Input, media::Transport};

    #[test]
    fn loopback_monitor_guard_requires_distinct_default_device() {
        assert!(conflicts(Some("Headset-A"), "headset-a"));
        assert!(!conflicts(Some("device-b"), "headset-a"));
        assert!(!conflicts(None, "device-b"));
    }
    fn fake() -> (Output, mpsc::Receiver<Packet>) {
        let (tx, rx) = mpsc::sync_channel(3);
        let (_, error) = mpsc::channel();
        (
            Output {
                tx,
                error,
                epoch: Arc::new(AtomicU64::new(0)),
            },
            rx,
        )
    }
    #[test]
    fn slow_output_and_stop_invalidate_every_queued_packet() {
        let (out, rx) = fake();
        for n in 0..4 {
            out.send(n * STEP, [500; SAMPLES], 20)
        }
        let stale = rx.try_iter().collect::<Vec<_>>();
        assert_eq!(stale.len(), 3);
        let epoch = out.epoch.clone();
        assert!(
            stale
                .iter()
                .all(|p| p.epoch != epoch.load(Ordering::Acquire))
        );
        out.send(4 * STEP, [100; SAMPLES], 30);
        drop(out);
        assert_ne!(rx.recv().unwrap().epoch, epoch.load(Ordering::Acquire));
    }
    fn file(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/capture/tests/media")
            .join(name)
    }
    #[test]
    fn seek_evicts_only_the_target_image_and_invalidates_queued_audio() {
        let (sink, rx) = fake();
        let frame = Arc::new(image::RgbaImage::new(2, 2));
        let mut bus = Audition {
            output: Some(sink),
            last: Some(3),
            pictures: Frames::from([(1, frame.clone()), (2, frame.clone())]),
            ..Default::default()
        };
        bus.output
            .as_ref()
            .unwrap()
            .send(3 * STEP, [800; SAMPLES], 20);
        let previous = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        bus.invalidate_seek(1);
        assert_ne!(
            previous.epoch,
            bus.output.as_ref().unwrap().epoch.load(Ordering::Acquire)
        );
        let mut frames = Frames::new();
        bus.render(&mut Players::default(), &mut frames, 3 * STEP);
        assert!(!frames.contains_key(&1));
        assert!(Arc::ptr_eq(&frames[&2], &frame));
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn repaint_never_advances_pcm_and_preserves_the_video_texture() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ImageStore::new(tmp.path());
        let mut scene = Scene::new(1, "试听".into());
        let clip = Clip::new(store.import_clip(&file("pulses.mp4")).unwrap());
        scene.add(Input::Media { clip }).unwrap();
        let mut players = Players::default();
        players.sync(&store, &scene).unwrap();
        players.prepare(Duration::from_secs(10)).unwrap();
        let mut bus = Audition::default();
        bus.sync_clips(&scene);
        assert!(!bus.enabled());
        let (sink, rx) = fake();
        bus.output = Some(sink);
        let mut frames = Frames::new();
        let deadline = Instant::now() + Duration::from_secs(6);
        let mut tick = 0;
        while frames.is_empty() {
            bus.render(&mut players, &mut frames, tick * STEP);
            let pkt = rx.recv_timeout(Duration::from_millis(250)).unwrap();
            assert_eq!(pkt.sample, tick * STEP);
            if !frames.is_empty() {
                break;
            }
            assert!(Instant::now() < deadline);
            tick += 1;
            std::thread::sleep(Duration::from_millis(10));
        }
        let before = frames.remove(&1).unwrap();
        bus.render(&mut players, &mut frames, tick * STEP);
        assert!(Arc::ptr_eq(&before, &frames[&1]));
        assert!(rx.try_recv().is_err());
        bus.render(&mut players, &mut frames, (tick + 3) * STEP);
        let packets = rx.try_iter().map(|x| x.sample).collect::<Vec<_>>();
        assert_eq!(
            packets,
            [(tick + 1) * STEP, (tick + 2) * STEP, (tick + 3) * STEP]
        );
        bus.render(&mut players, &mut frames, (tick + 17) * STEP);
        assert_eq!(rx.try_iter().count(), 1);
    }
    #[test]
    fn only_monitor_mix_reaches_the_local_device_and_changing_files_disarms_it() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ImageStore::new(tmp.path());
        let mut scene = Scene::new(1, "试听".into());
        let mut clip = Clip::new(store.import_clip(&file("stereo.m4a")).unwrap());
        clip.sends.stream = false;
        clip.sends.recording = false;
        scene.add(Input::Media { clip: clip.clone() }).unwrap();
        let mut players = Players::default();
        players.sync(&store, &scene).unwrap();
        players.prepare(Duration::from_secs(10)).unwrap();
        let mut bus = Audition::default();
        bus.sync_clips(&scene);
        assert!(!bus.enabled());
        let (sink, rx) = fake();
        let epoch = sink.epoch.clone();
        bus.output = Some(sink);
        let mut frames = Frames::new();
        let mut peak = 0;
        for t in 0..10 {
            bus.render(&mut players, &mut frames, t * STEP);
            let p = rx.recv_timeout(Duration::from_millis(250)).unwrap();
            assert_eq!(p.gain, 40);
            peak = peak.max(p.pcm.iter().map(|v| v.unsigned_abs()).max().unwrap());
            std::thread::sleep(Duration::from_millis(6));
        }
        assert!(peak > 1600);
        players.control(1, Transport::Pause);
        bus.reset();
        bus.render(&mut players, &mut frames, 10 * STEP);
        let paused = rx.recv_timeout(Duration::from_millis(250)).unwrap();
        assert!(paused.pcm.iter().all(|n| *n == 0));
        clip.sends.stream = true;
        clip.sends.monitor = false;
        scene.layers[0].input = Input::Media { clip: clip.clone() };
        bus.sync_clips(&scene);
        assert!(!bus.enabled());
        assert_ne!(paused.epoch, epoch.load(Ordering::Acquire));
        players.control(1, Transport::Play);
        players.sync(&store, &scene).unwrap();
        bus.render(&mut players, &mut frames, 11 * STEP);
        assert_eq!(bus.peak, 0);
        bus.output = Some(fake().0);
        scene.layers[0].input = Input::Media {
            clip: Clip::new(store.import_clip(&file("stereo.mp3")).unwrap()),
        };
        bus.sync_clips(&scene);
        assert!(!bus.enabled());
    }
}

use super::trial::Trial;
use eframe::egui;
use orange_capture::audio::{self, Devices, Kind, Track};
use orange_program::{
    mix::{Fader, InputBlock, Levels, MediaBuses, Meter, Router},
    monitor_feed::{RATE, SAMPLES},
};
use std::sync::mpsc;

#[derive(Default)]
struct Lane {
    choices: Devices,
    scan: Option<mpsc::Receiver<Result<Devices, &'static str>>>,
    error: Option<&'static str>,
    source: Option<Source>,
}
enum Source {
    Device {
        id: String,
        name: String,
        track: Track,
    },
    Tone {
        hz: u32,
    },
}
impl Lane {
    fn live(&self) -> bool {
        self.source.is_some()
    }
    fn physical(&self) -> bool {
        matches!(self.source, Some(Source::Device { .. }))
    }
    fn clear_audio(&self) {
        if let Some(Source::Device { track, .. }) = &self.source {
            track.clear()
        }
    }
    fn read(&self, tick: u64, flush: bool) -> InputBlock {
        match &self.source {
            Some(Source::Device { track, .. }) => {
                if flush {
                    track.clear()
                }
                track.read_block()
            }
            Some(Source::Tone { hz }) => {
                let start = tick * SAMPLES as u64;
                let pcm = std::array::from_fn(|i| {
                    let phase = ((start + i as u64) % u64::from(RATE)) * u64::from(*hz);
                    (4096. * (phase as f64 * std::f64::consts::TAU / f64::from(RATE)).sin()).round()
                        as i16
                });
                InputBlock {
                    clock: Default::default(),
                    pcm,
                    // Synthesized on this tick, with no device backlog that
                    // predates a route change. Do not mask a fresh tone block.
                    queued: 0,
                    consumed: SAMPLES,
                    reset: flush,
                }
            }
            None => InputBlock::default(),
        }
    }
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        kind: Kind,
        scope: Option<&orange_capture::Scope>,
    ) -> bool {
        let (title, tone) = match kind {
            Kind::Microphone => ("麦克风", 440),
            Kind::System => ("系统声音", 660),
        };
        let mut changed = false;
        if let Some(rx) = &self.scan {
            match rx.try_recv() {
                Ok(result) => {
                    self.scan = None;
                    match result {
                        Ok(list) if !list.is_empty() => self.choices = list,
                        Ok(_) => self.error = Some("没有找到可用设备"),
                        Err(e) => self.error = Some(e),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.scan = None;
                    self.error = Some("设备读取中断");
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(120));
                }
            }
        }
        ui.push_id(("input", title), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(title);
                if let Some(source) = &self.source {
                    match source {
                        Source::Device { name, track, .. } => {
                            let h = track.health();
                            ui.label(name);
                            ui.label(h.state);
                            ui.weak(format!(
                                "重连 {} · 丢弃 {} 点 · 缺口 {} 次 · 缓冲 {} ms · 校正 {:+} ppm",
                                h.reconnects, h.dropped, h.gaps, h.buffered_ms, h.correction_ppm
                            ));
                            if h.split_packets>0{
                                ui.weak(format!("分批接收 {} 包 · 先入队 {} 点",h.split_packets,h.prefix_samples));
                            }
                            if h.space_waits > 0 {
                                ui.weak(format!(
                                    "等待缓冲空间 {} 次 · 超时 {} 次 · 最长 {:.2} ms · 超时丢弃 {} 点",
                                    h.space_waits, h.space_timeouts, h.max_space_wait_us as f64/1000., h.timeout_dropped
                                ));
                            }
                        }
                        Source::Tone { hz } => {
                            ui.label(format!("测试音 {hz} Hz · 未连接设备"));
                        }
                    }
                    if ui.button("断开").clicked() {
                        *self = Self::default();
                        changed = true;
                    }
                } else if self.scan.is_some() || !self.choices.is_empty() {
                    if self.scan.is_some() {
                        ui.label("读取中…");
                    }
                    if ui.small_button("取消选择").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        *self = Self::default();
                    }
                } else {
                    if ui.button(format!("选择{title}")).clicked() {
                        let (ctx, (tx, rx)) = (ui.ctx().clone(), mpsc::channel());
                        self.scan = Some(rx);
                        self.error = None;
                        std::thread::spawn(move || {
                            let _ = tx.send(audio::devices(kind));
                            ctx.request_repaint();
                        });
                    }
                    if ui.button(format!("测试音 {tone} Hz")).clicked() {
                        self.source = Some(Source::Tone { hz: tone });
                        self.error = None;
                        changed = true;
                    }
                    if let Some(e) = self.error {
                        ui.colored_label(ui.visuals().warn_fg_color, e);
                    }
                }
            });
            if !self.choices.is_empty() {
                ui.weak(if kind == Kind::Microphone {
                    "点击具体麦克风后开始采集。静音仍在采集，断开才会释放。"
                } else if cfg!(target_os = "macos") {
                    "点击后采集其他应用的声音，包含通知。关联显示器用于建立采集，不限制到单个窗口。"
                } else {
                    "点击后采集指定播放设备上的所有声音，包含通知。"
                });
                let mut picked = None;
                egui::ScrollArea::vertical()
                    .max_height(105.)
                    .id_salt("choices")
                    .show(ui, |ui| {
                        for (i, (_, name)) in self.choices.iter().enumerate() {
                            if ui.button(format!("连接 {} · {name}", i + 1)).clicked() {
                                picked = Some(i);
                            }
                        }
                    });
                if let Some(i) = picked {
                    let (id, name) = self.choices.swap_remove(i);
                    self.choices.clear();
                    match Track::start_in(kind, id.clone(), scope) {
                        Ok(track) => {
                            self.source = Some(Source::Device { id, name, track });
                            changed = true;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
            }
        });
        changed
    }
}

pub(super) struct Desk {
    pub open: bool,
    mic: Lane,
    system: Lane,
    pub levels: Levels,
    last: Levels,
    router: Router,
    meters: [Meter; 3],
    pub trial: Trial,
    notice: String,
}
fn starting_levels() -> Levels {
    let mut levels = Levels::default();
    levels.routes.monitor.microphone = false;
    levels.routes.monitor.system = false;
    levels
}
impl Default for Desk {
    fn default() -> Self {
        let levels = starting_levels();
        Self {
            open: false,
            mic: Default::default(),
            system: Default::default(),
            levels,
            last: levels,
            router: Default::default(),
            meters: Default::default(),
            trial: Default::default(),
            notice: String::new(),
        }
    }
}

fn level(ui: &mut egui::Ui, peak: u16) {
    let db = 20. * (f32::from(peak.max(1)) / 32768.).log10();
    ui.add(
        egui::ProgressBar::new(((db + 60.) / 60.).clamp(0., 1.))
            .desired_width(92.)
            .text(if peak == 0 {
                "静音".into()
            } else {
                format!("{db:.1} dB")
            }),
    );
}
fn channel(
    ui: &mut egui::Ui,
    title: &str,
    peak: u16,
    fader: &mut Fader,
    ms: &mut u16,
    send: [&mut bool; 3],
) {
    ui.push_id(title, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(title);
            level(ui, peak);
            ui.add(egui::Slider::new(&mut fader.percent, 0..=150).suffix("%"));
            ui.checkbox(&mut fader.muted, "静音");
            ui.add(
                egui::DragValue::new(ms)
                    .range(0..=1000)
                    .prefix("延迟 ")
                    .suffix(" ms"),
            );
            for (v, label) in send.into_iter().zip(["推流", "录制", "监听"]) {
                ui.checkbox(v, label);
            }
        });
    });
}
impl Desk {
    pub fn demo(&mut self) {
        self.disconnect();
        self.open = true;
        self.mic.source = Some(Source::Tone { hz: 440 });
        self.system.source = Some(Source::Tone { hz: 660 });
    }
    pub fn device_choices(&self) -> [Option<(String, String)>; 2] {
        [&self.mic, &self.system].map(|lane| match &lane.source {
            Some(Source::Device { id, name, .. }) => Some((id.clone(), name.clone())),
            _ => None,
        })
    }
    pub fn frozen(&self) -> Result<orange_program::mix::Mix, &'static str> {
        fn source(lane: &Lane) -> Result<Option<String>, &'static str> {
            match &lane.source {
                Some(Source::Device { id, .. }) => Ok(Some(id.clone())),
                Some(Source::Tone { .. }) => Err("请先断开调音台测试音，再录制或推流"),
                None => Ok(None),
            }
        }
        Ok(orange_program::mix::Mix {
            microphone: source(&self.mic)?,
            system: source(&self.system)?,
            levels: self.levels,
        })
    }
    pub fn active(&self) -> bool {
        self.mic.live() || self.system.live()
    }
    pub fn loopback(&self) -> Option<String> {
        match &self.system.source {
            Some(Source::Device { id, .. }) => Some(id.clone()),
            _ => None,
        }
    }
    pub fn audible(&self, has_monitor_clip: bool) -> bool {
        let m = self.levels.routes.monitor;
        (m.microphone && self.mic.live())
            || (m.system && self.system.live())
            || (m.programme && has_monitor_clip)
    }
    pub fn disconnect(&mut self) {
        self.trial.running = false;
        self.mic = Lane::default();
        self.system = Lane::default();
        self.router = Router::default();
        self.meters = Default::default();
        self.levels = starting_levels();
        self.last = self.levels;
    }
    pub fn flush(&mut self) {
        self.mic.clear_audio();
        self.system.clear_audio();
        self.router = Router::default();
        self.meters = Default::default();
    }
    pub fn mix(&mut self, tick: u64, media: &MediaBuses) -> orange_program::mix::Outputs {
        let l = self.levels;
        let resume = self.last.mute_all && !l.mute_all;
        let mic = self.mic.read(
            tick,
            resume || (self.last.microphone.gain() == 0 && l.microphone.gain() != 0),
        );
        let system = self.system.read(
            tick,
            resume || (self.last.system.gain() == 0 && l.system.gain() != 0),
        );
        let out = self
            .router
            .mix(l, media, Some(&[0; SAMPLES]), &mic, &system);
        self.last = l;
        self.meters = [out.stream.meter, out.recording.meter, out.monitor.meter];
        self.trial.push(tick, &out.recording.pcm);
        out
    }
    pub fn toolbar(&mut self, ui: &mut egui::Ui, monitoring: bool) -> bool {
        let mut cut = false;
        ui.toggle_value(&mut self.open, "调音台");
        if self.mic.physical() {
            ui.colored_label(egui::Color32::from_rgb(255, 173, 113), "麦克风已启用");
        }
        if self.system.physical() {
            ui.colored_label(egui::Color32::from_rgb(255, 173, 113), "系统声音已启用");
        }
        if self.active() && !self.mic.physical() && !self.system.physical() {
            ui.label("测试音");
        }
        if self.trial.running {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("试录 {:.1} s", self.trial.seconds()),
            );
            if ui.button("停止试录").clicked() {
                self.trial.running = false;
            }
        } else if self.trial.pending() {
            ui.label("试录未保存");
        }
        if (self.active() || monitoring || self.trial.running)
            && ui.button("断开预览音频").clicked()
        {
            self.disconnect();
            cut = true;
        }
        cut
    }
    pub fn uses_audio(&self, id: u64) -> bool {
        [&self.mic,&self.system].into_iter().any(|lane| matches!(&lane.source,Some(Source::Device{track,..}) if track.health().instance==Some(id)))
    }
    pub fn panel(
        &mut self,
        ui: &mut egui::Ui,
        clock: u64,
        media: bool,
        scope: Option<&orange_capture::Scope>,
    ) -> bool {
        if !self.open {
            return false;
        }
        let mut changed = false;
        let mut visible = true;
        let screen = ui.ctx().content_rect();
        egui::Window::new("调音台")
            .default_pos(egui::pos2(
                (screen.right() - 665.).max(8.),
                (screen.bottom() - 365.).max(110.),
            ))
            .id(egui::Id::new("studio-audio-desk"))
            .open(&mut visible)
            .default_size([610., 290.])
            .vscroll(true)
            .show(ui.ctx(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong("混音预检");
                    ui.weak("推流与录制列只预演路由，不会开播。试听前请戴耳机。");
                    if ui.small_button("收起").clicked() {
                        self.open = false;
                    }
                });
                #[cfg(target_os = "macos")]
                ui.weak("读取来源可能请求麦克风或录屏授权。系统声音包含其他应用和通知。");
                let mic_change = self.mic.show(ui, Kind::Microphone, scope);
                let sys_change = self.system.show(ui, Kind::System, scope);
                changed = mic_change || sys_change;
                if changed {
                    if mic_change {
                        self.levels.routes.monitor.microphone = false;
                    }
                    if sys_change {
                        self.levels.routes.monitor.system = false;
                    }
                    self.flush();
                    self.trial.running = false;
                }
                ui.separator();
                let l = &mut self.levels;
                let r = &mut l.routes;
                let mut raw = self.meters[0];
                for m in &self.meters[1..] {
                    raw.programme = raw.programme.max(m.programme);
                }
                if self.mic.live() {
                    channel(
                        ui,
                        "麦克风",
                        raw.microphone,
                        &mut l.microphone,
                        &mut l.effects.mic_ms,
                        [
                            &mut r.stream.microphone,
                            &mut r.recording.microphone,
                            &mut r.monitor.microphone,
                        ],
                    );
                }
                if self.system.live() {
                    channel(
                        ui,
                        "系统声",
                        raw.system,
                        &mut l.system,
                        &mut l.effects.system_ms,
                        [
                            &mut r.stream.system,
                            &mut r.recording.system,
                            &mut r.monitor.system,
                        ],
                    );
                }
                if media {
                    channel(
                        ui,
                        "素材声",
                        raw.programme,
                        &mut l.programme,
                        &mut l.effects.media_ms,
                        [
                            &mut r.stream.programme,
                            &mut r.recording.programme,
                            &mut r.monitor.programme,
                        ],
                    );
                }
                crate::ducking::controls(ui, &mut self.levels, true);
                crate::compression::controls(ui, &mut self.levels.effects, true);
                crate::compression::equalizer::controls(ui, &mut self.levels.effects, true);
                if self.levels.duck_background {
                    crate::ducking::detector(
                        ui,
                        self.levels.ducking.threshold_db,
                        self.meters.map(|m| m.duck_rms),
                    );
                    ui.weak("预演不含角色语音。开播后可在「本场讲话压低」中单独调整。");
                }
                if self.active() || media {
                    ui.horizontal_wrapped(|ui| {
                        let l = &mut self.levels;
                        ui.checkbox(&mut l.mute_all, "全场静音");
                        if self.mic.live() {
                            let mut noise = l.effects.noise_floor_db.is_some();
                            if ui.checkbox(&mut noise, "麦克风降噪").changed() {
                                l.effects.noise_floor_db = noise.then_some(-48)
                            }
                            if let Some(db) = &mut l.effects.noise_floor_db {
                                ui.add(egui::DragValue::new(db).range(-65..=-25).suffix(" dB"));
                            }
                        }
                        let mut limited = l.effects.ceiling_db.is_some();
                        if ui.checkbox(&mut limited, "限幅").changed() {
                            l.effects.ceiling_db = limited.then_some(-3)
                        }
                        if let Some(db) = &mut l.effects.ceiling_db {
                            ui.add(egui::DragValue::new(db).range(-18..=-1).suffix(" dB"));
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (label, meter) in ["推流", "录制", "监听"].into_iter().zip(self.meters)
                        {
                            ui.label(label);
                            level(ui, meter.output);
                            crate::ducking::meter(ui, meter);
                            crate::compression::meter(ui, meter);
                            if meter.clipped {
                                ui.colored_label(ui.visuals().warn_fg_color, "过载");
                            }
                        }
                    });
                }
                if crate::loudness::panel(ui, self.meters.map(|m| m.loudness), true) {
                    self.router.reset_loudness();
                    for meter in &mut self.meters {
                        meter.loudness = None;
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if self.trial.running {
                        if ui.button("结束并保留试录").clicked() {
                            self.trial.running = false;
                        }
                    } else if !self.trial.pcm.is_empty() {
                        ui.label(format!(
                            "已试录 {:.2} 秒 · {} 个补静音块",
                            self.trial.seconds(),
                            self.trial.gaps
                        ));
                        if ui.button("保存 WAV…").clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("音频", &["wav"])
                                .set_file_name("试听.wav")
                                .save_file()
                        {
                            self.notice = match self.trial.save(&path) {
                                Ok(()) => format!("已保存 · {}", path.display()),
                                Err(_) => "未写入，请选择未使用的文件名并检查权限".into(),
                            };
                        }
                        if ui.button("丢弃试录").clicked() {
                            self.trial = Trial::default();
                            self.notice.clear();
                        }
                    } else if ui
                        .add_enabled(self.active() || media, egui::Button::new("试录 10 秒"))
                        .clicked()
                    {
                        self.flush();
                        self.trial.start(clock);
                    }
                    ui.weak("只取录制列，保存前仅保存在内存中。");
                });
                if !self.notice.is_empty() {
                    ui.weak(&self.notice);
                }
            });
        self.open &= visible;
        changed
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn rig() -> Desk {
        let mut mixer = Desk::default();
        mixer.demo();
        mixer
    }
    #[test]
    fn trial_adjusts_the_mic_spectrum_without_changing_the_system_tone() {
        let mut d = rig();
        d.levels.effects.mic_eq = Some(orange_program::mix::SpeechEq {
            low_db: -9,
            mid_db: 0,
            high_db: 0,
        });
        let (mic, system) = trial_tones(&mut d);
        println!(
            "Rehearsal EQ {}",
            serde_json::json!({"mic_440":mic,"system_660":system,"gaps":d.trial.gaps})
        );
        assert!((mic - 3349.24).abs() < 2., "{mic}");
        assert!((system - 4096.).abs() < 2.);
        assert_eq!(d.trial.gaps, 0);
    }

    #[test]
    fn trial_compresses_the_mic_test_tone_without_changing_the_system_tone() {
        let mut d = rig();
        d.levels.effects.mic_compressor = Some(orange_program::mix::Compressor {
            threshold_db: -30,
            ratio: 4,
            attack_ms: 4,
            release_ms: 180,
        });
        let (mic, system) = trial_tones(&mut d);
        assert!((1400.0..1500.0).contains(&mic));
        assert!((system - 4096.).abs() < 2.);
        assert!(d.meters[1].mic_compression_db10 > 80);
        assert_eq!(d.meters[2].mic_compression_db10, 0);
        assert_eq!(d.trial.gaps, 0);
    }
    fn trial_tones(d: &mut Desk) -> (f64, f64) {
        d.trial.start(0);
        for tick in 0..10 {
            d.mix(tick, &[[0; SAMPLES]; 3]);
        }
        let pcm = &d.trial.pcm[5 * SAMPLES..];
        (magnitude(pcm, 440.), magnitude(pcm, 660.))
    }
    #[test]
    fn rehearsal_loudness_tracks_the_routed_pcm_and_reset_keeps_the_trial() {
        let mut d = rig();
        d.trial.start(0);
        d.levels.routes.recording.system = false;
        for tick in 0..75 {
            d.mix(tick, &[[0; SAMPLES]; 3]);
        }
        let [stream, recording, monitor] = d.meters.map(|m| m.loudness.unwrap());
        assert_eq!(stream.tenths, 30);
        assert!(stream.short.unwrap() > recording.short.unwrap());
        assert_eq!(monitor.short, None);
        assert_eq!(monitor.integrated, None);
        d.router.reset_loudness();
        let next = d.mix(75, &[[0; SAMPLES]; 3]);
        assert_eq!(next.recording.meter.loudness.unwrap().tenths, 0);
        assert!(next.recording.meter.output > 4000);
        assert_eq!(d.trial.pcm.len(), 76 * SAMPLES);
        assert_eq!(d.trial.gaps, 0);
    }

    #[test]
    fn only_explicit_monitor_routes_and_disconnect_is_terminal() {
        let mut d = rig();
        assert!(!d.audible(false));
        let blank = [[0; SAMPLES]; 3];
        d.trial.start(0);
        let main = d.mix(0, &blank);
        assert_eq!(main.monitor.pcm, [0; SAMPLES]);
        assert!(main.recording.meter.output > 6000);
        d.levels.routes.monitor.microphone = true;
        d.mix(1, &blank);
        assert!(d.mix(2, &blank).monitor.meter.output >= 4095);
        d.disconnect();
        assert!(!d.active() && !d.trial.running && d.trial.pending());
        assert_eq!(d.trial.pcm.len(), 3 * SAMPLES);
        let detached = d.mix(3, &blank);
        assert_eq!(detached.recording.pcm, [0; SAMPLES]);
        assert_eq!(detached.monitor.pcm, [0; SAMPLES]);
        assert_eq!(d.trial.pcm.len(), 3 * SAMPLES);
    }
    #[test]
    fn switching_a_lane_cancels_scans_and_cannot_start_late_audio() {
        let mut d = Desk::default();
        let (tx, rx) = mpsc::channel();
        d.mic.scan = Some(rx);
        d.disconnect();
        assert!(
            tx.send(Ok(vec![(String::from("late"), String::from("late"))]))
                .is_err()
        );
        assert!(!d.active());
    }
    fn magnitude(pcm: &[i16], freq: f64) -> f64 {
        let (mut real, mut imag) = (0., 0.);
        for (i, &v) in pcm.iter().enumerate() {
            let phase = std::f64::consts::TAU * i as f64 * freq / f64::from(RATE);
            real += f64::from(v) * phase.cos();
            imag += f64::from(v) * phase.sin();
        }
        2. * real.hypot(imag) / pcm.len() as f64
    }
    #[test]
    fn ducking_trial_preserves_mic_and_isolates_the_system_and_media_beds() {
        use orange_program::mix::{DuckTarget, DuckTrigger, Ducking};
        let mut desk = rig();
        desk.levels.duck_background = true;
        desk.levels.ducking = Ducking {
            trigger: DuckTrigger::Microphone,
            target: DuckTarget::System,
            floor_percent: 40,
            attack_ms: 25,
            hold_ms: 250,
            release_ms: 250,
            ..Default::default()
        };
        desk.levels.routes.stream.microphone = false;
        desk.levels.routes.monitor.microphone = true;
        desk.levels.routes.monitor.system = true;
        let mut stream = Trial::default();
        let mut monitor = Trial::default();
        desk.trial.start(0);
        stream.start(0);
        monitor.start(0);
        for tick in 0..250 {
            match tick {
                50 => desk.levels.ducking.target = DuckTarget::Both,
                100 => desk.levels.ducking.target = DuckTarget::Media,
                150 => desk.levels.ducking.trigger = DuckTrigger::Presenter,
                200 => desk.levels.duck_background = false,
                _ => {}
            }
            let music = Lane {
                source: Some(Source::Tone { hz: 880 }),
                ..Default::default()
            }
            .read(tick, false);
            let out = desk.mix(tick, &[music.pcm.map(i32::from); 3]);
            stream.push(tick, &out.stream.pcm);
            monitor.push(tick, &out.monitor.pcm);
        }
        let values = [&stream, &desk.trial, &monitor].map(|bus| {
            assert_eq!(bus.seconds(), 10.);
            assert_eq!(bus.gaps, 0);
            [0, 2, 4, 6, 8].map(|sec| {
                let at = 48000 * sec + 24000;
                [440., 660., 880.].map(|hz| magnitude(&bus.pcm[at..at + 48000], hz))
            })
        });
        let active = [
            [4096, 1638, 4096],
            [4096, 1638, 1638],
            [4096, 4096, 1638],
            [4096; 3],
            [4096; 3],
        ];
        let expected = [[[0, 4096, 4096]; 5], active, active];
        for (v, want) in values
            .iter()
            .flatten()
            .flatten()
            .zip(expected.iter().flatten().flatten())
        {
            assert!((v - f64::from(*want)).abs() < 2., "{values:?}");
        }
        eprintln!(
            "Desk ducking evidence {}",
            serde_json::json!({"frequencies":[440,660,880],
                "order":["stream","recording","monitor"],"seconds":10,"gaps":0,
                "phases":["system","both","media","presenter_only","off"],"amplitudes":values})
        );
    }

    #[test]
    fn measured_routing_silence_and_offset_on_the_recording_bus() {
        let mut desk = rig();
        let mut stream = Trial::default();
        let mut monitor = Trial::default();
        desk.trial.start(0);
        stream.start(0);
        monitor.start(0);
        for tick in 0..250 {
            let routes = &mut desk.levels.routes;
            if tick == 0 {
                // Recording hears the microphone, stream hears system, monitor hears music.
                routes.recording.programme = false;
                routes.recording.system = false;
                routes.stream.microphone = false;
                routes.stream.programme = false;
            }
            if tick == 50 {
                routes.recording.system = true;
                routes.recording.microphone = false;
                routes.stream.system = false;
                routes.stream.microphone = true;
            }
            if tick == 100 {
                desk.levels.mute_all = true;
            }
            if tick == 150 {
                desk.levels.mute_all = false;
                routes.recording.microphone = true;
                routes.recording.system = false;
                desk.levels.effects.mic_ms = 200;
            }
            if tick == 200 {
                desk.levels.effects.mic_ms = 0;
                routes.recording.system = true;
                routes.recording.programme = true;
                desk.levels.programme.percent = 50;
            }
            let music = Lane {
                source: Some(Source::Tone { hz: 880 }),
                ..Default::default()
            }
            .read(tick, false);
            let out = desk.mix(tick, &[music.pcm.map(i32::from); 3]);
            stream.push(tick, &out.stream.pcm);
            monitor.push(tick, &out.monitor.pcm);
        }
        assert_eq!(desk.trial.seconds(), 10.);
        assert_eq!(desk.trial.gaps, 0);
        let buses = [&stream, &desk.trial, &monitor];
        for bus in buses {
            assert!(
                bus.pcm[100 * SAMPLES..150 * SAMPLES]
                    .iter()
                    .all(|&p| p == 0)
            );
        }
        assert!(
            desk.trial.pcm[150 * SAMPLES..155 * SAMPLES]
                .iter()
                .all(|&p| p == 0)
        );
        assert!(
            desk.trial.pcm[155 * SAMPLES..156 * SAMPLES]
                .iter()
                .any(|v| v.abs() > 3000)
        );
        let values = buses.map(|bus| {
            [0, 2, 4, 6, 8].map(|sec| {
                let start = sec * 48000 + 24000;
                [440., 660., 880.].map(|hz| magnitude(&bus.pcm[start..start + 48000], hz))
            })
        });
        let expected = [
            [
                [0, 4096, 0],
                [4096, 0, 0],
                [0, 0, 0],
                [4096, 0, 0],
                [4096, 0, 0],
            ],
            [
                [4096, 0, 0],
                [0, 4096, 0],
                [0, 0, 0],
                [4096, 0, 0],
                [4096, 4096, 2048],
            ],
            [
                [0, 0, 4096],
                [0, 0, 4096],
                [0, 0, 0],
                [0, 0, 4096],
                [0, 0, 2048],
            ],
        ];
        for (samples, levels) in values.iter().flatten().zip(expected.iter().flatten()) {
            for (v, want) in samples.iter().zip(levels) {
                assert!(
                    (v - f64::from(*want)).abs() < 2.,
                    "{samples:?} vs {levels:?}"
                );
            }
        }
        if let Some(out) = std::env::var_os("ORANGE_TEST_SOUND_DESK") {
            let out = std::path::PathBuf::from(out);
            std::fs::create_dir(&out).unwrap();
            stream.save(&out.join("stream.wav")).unwrap();
            desk.trial.save(&out.join("recording.wav")).unwrap();
            monitor.save(&out.join("monitor.wav")).unwrap();
            let result = serde_json::json!({
                "version":env!("CARGO_PKG_VERSION"),"platform":std::env::consts::OS,
                "architecture":std::env::consts::ARCH,"hardware_inputs":false,"played_to_device":false,
                "rate":RATE,"delay_samples":5*SAMPLES,"channels":["stream","recording","monitor"],
                "frequencies":[440,660,880],"start_seconds":[0,2,4,6,8],"amplitudes":values
            });
            std::fs::write(
                out.join("result.json"),
                serde_json::to_vec_pretty(&result).unwrap(),
            )
            .unwrap();
        }
    }
}

//! Independent programme playback. No persisted device preferences and
//! no automatic switch to an unselected endpoint after device loss.
use super::*;
use crate::production::worker::Run;

pub(crate) struct Player {
    selector: Selector,
    live: Option<Live>,
    settings: Settings,
    note: String,
    quiet_on_question: bool,
    asking: bool,
    open: OpenOutput,
}
impl Default for Player {
    fn default() -> Self {
        Self {
            live: None,
            selector: Default::default(),
            settings: Settings::new(Prefs {
                volume: 40,
                ..Default::default()
            }),
            note: String::new(),
            quiet_on_question: true,
            asking: false,
            open: native_output,
        }
    }
}

fn eligible(s: &Value) -> bool {
    s["source"] == "publishing"
        && s["scene"]["version"].is_number()
        && s["standby"]["active"] == false
        && s["standby"]["pending"] == false
        && s["standby"]["fallback"] != true
        && s["session_id"].as_str().is_some_and(|id| !id.is_empty())
}
fn current_picture(s: &Value, at: u64) -> bool {
    eligible(s)
        && crate::production::curtain::accepts_picture(&s["scene"], at)
        && s["scene"]["media_cue"]["last"]["sample_48k"]
            .as_u64()
            .is_none_or(|sample| at >= sample)
        && s["scene"]["layer_mix"]["last"]["sample_48k"]
            .as_u64()
            .is_none_or(|sample| at >= sample)
        && ["standby", "scene"]
            .iter()
            .all(|k| s[*k]["sample_48k"].as_u64().is_none_or(|v| at >= v))
}

impl Player {
    pub(crate) fn stop(&mut self) {
        self.live = None;
        self.note.clear();
    }
    pub(crate) fn tap(&self) -> Tap {
        self.selector.tap
    }
    pub(crate) fn active(&self) -> bool {
        self.live.is_some()
    }
    fn gain(&self) -> u8 {
        if self.asking && self.quiet_on_question {
            0
        } else {
            self.settings.prefs.gain()
        }
    }
    fn apply(&self) {
        if let Some(live) = &self.live {
            live.control.volume(self.gain());
        }
    }
    pub(crate) fn question(&mut self, active: bool) {
        self.asking = active;
        self.apply();
    }
    fn start(&mut self, ctx: &egui::Context, run: &Run, s: &Value, canvas: Canvas) {
        if !eligible(s) {
            return;
        }
        let session = s["session_id"].as_str().unwrap();
        let Some((addr, token)) = run.listener(session) else {
            self.note = "本场监听尚未就绪".into();
            return;
        };
        self.note.clear();
        let mut prefs = self.settings.prefs.clone();
        prefs.volume = self.gain();
        self.live = Some(Live::start(
            addr,
            token,
            session.to_owned(),
            canvas,
            prefs,
            ctx.clone(),
            Policy {
                tap: self.selector.tap,
                reconnect: false,
                open: self.open,
            },
        ));
    }

    fn validate(&mut self, s: &Value, canvas: Canvas) {
        let Some(live) = &self.live else {
            return;
        };
        if !eligible(s) || s["session_id"] != live.session {
            self.stop();
        } else if !live.control.running.load(Ordering::Acquire) {
            self.note = live.control.state.lock().unwrap().status.clone();
            self.live = None;
        } else if live.canvas != canvas {
            self.stop();
            self.note = "监看画幅已切换，请重新开启节目监听。".into();
        }
    }
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        run: &Run,
        s: &Value,
        canvas: Canvas,
    ) -> Option<(u64, Arc<egui::ColorImage>)> {
        self.validate(s, canvas);
        let routes = s["monitor_routes"] == 1 && eligible(s);
        let stream = routes
            && s["destinations"]
                .as_array()
                .is_some_and(|ds| ds.iter().any(|d| d["canvas"] == canvas.key()));
        let recording = routes
            .then(|| Tap::recording(&s["recording"], canvas))
            .flatten();
        if self.selector.show(
            ui,
            s["session_id"].as_str().unwrap_or_default(),
            canvas,
            stream,
            recording,
        ) {
            self.stop();
            self.note = "监听来源已更改，请核对后开启节目监听。".into();
        }
        let old = self.settings.prefs.device.clone();
        ui.horizontal_wrapped(|ui| {
            if self.active() {
                if ui.button("关闭节目监听").clicked() {
                    self.stop();
                }
            } else if ui
                .add_enabled(eligible(s), egui::Button::new("开启节目监听"))
                .clicked()
            {
                self.start(ui.ctx(), run, s, canvas);
            }
            if !self.active() {
                let label = if self.settings.prefs.device.is_empty() {
                    "系统默认输出"
                } else {
                    self.settings.prefs.label.as_str()
                };
                ui.label(format!("{label} · {}%", self.gain()));
            }
            ui.weak("请使用耳机。音量和静音只影响本机播放。");
        });
        ui.collapsing("本机监听设置", |ui| {
            self.settings.controls(ui);
            ui.checkbox(&mut self.quiet_on_question, "按住提问时暂停本机监听");
            if !self.settings.error.is_empty() {
                ui.label(&self.settings.error);
            }
        });
        if old != self.settings.prefs.device && self.active() {
            self.stop();
            self.note = "播放设备已更改，请确认后重新开启节目监听。".into();
        }
        if !self.note.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.note);
        }
        self.apply();
        let live = self.live.as_ref()?;
        let state = live.control.state.lock().unwrap();
        if let Some(sample) = state.sample() {
            if state.resets > 0 {
                ui.weak(format!("播放缓冲已重新对时 {} 次", state.resets));
            }
            let level = if self.asking && self.quiet_on_question {
                "提问期间本机静音".to_owned()
            } else if self.settings.prefs.gain() == 0 {
                "本机静音".to_owned()
            } else if state.output_peak == 0 {
                "无声".to_owned()
            } else {
                format!(
                    "{:.1} dBFS",
                    20.0 * (f64::from(state.output_peak) / 32768.).log10()
                )
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{} · {}% · {level} · 监听时间 {:.2} 秒",
                    state.label,
                    self.gain(),
                    sample as f64 / f64::from(RATE)
                ));
                if let Some(lag) = state.lag_ms {
                    ui.weak(format!("本机估计延迟 {lag} ms")).on_hover_text(
                        "按媒体进程出块时间和播放设备时钟估算，未包含扬声器及平台缓冲。",
                    );
                }
            });
        } else {
            ui.label("正在接入本场监听，等待设备时钟…");
        }
        ui.ctx().request_repaint_after(Duration::from_millis(20));
        state.picture().filter(|(at, _)| current_picture(s, *at))
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    struct Clock;
    impl Output for Clock {
        fn id(&self) -> &str {
            "synthetic-output"
        }
        fn label(&self) -> &str {
            "模拟播放时钟"
        }
        fn still_default(&self) -> Result<bool> {
            Ok(true)
        }
        fn reset(&mut self) -> Result<()> {
            Ok(())
        }
        fn write(
            &mut self,
            sample: u64,
            pcm: &[i16; SAMPLES],
            gain: u8,
        ) -> Result<(bool, u16, Option<u64>)> {
            let peak = pcm
                .iter()
                .map(|v| ((i32::from(*v) * i32::from(gain)) / 100).unsigned_abs() as u16)
                .max()
                .unwrap();
            Ok((false, peak, Some(sample.saturating_sub(SAMPLES as u64))))
        }
    }
    // Real output-clock test. Even an incorrect gain or a UI regression
    // cannot play test audio on this device. No system volume changes.
    struct Silent(device::Sink);
    impl Output for Silent {
        fn id(&self) -> &str {
            &self.0.id
        }
        fn label(&self) -> &str {
            "静音设备时钟"
        }
        fn still_default(&self) -> Result<bool> {
            self.0.still_default()
        }
        fn reset(&mut self) -> Result<()> {
            self.0.reset()
        }
        fn write(
            &mut self,
            sample: u64,
            _: &[i16; SAMPLES],
            gain: u8,
        ) -> Result<(bool, u16, Option<u64>)> {
            if gain != 0 {
                return Err("静音测试不允许播放".into());
            }
            let (reset, peak) = self.0.write(sample, &[0; SAMPLES], 0)?;
            Ok((reset, peak, self.0.playing_sample()?))
        }
    }
    #[derive(Debug)]
    pub(crate) struct Reading {
        pub sample: u64,
        pub picture: u64,
        pub peak: u16,
        pub output: u16,
        pub lag: u64,
        pub size: [usize; 2],
        pub centre: [u8; 4],
    }
    impl Player {
        pub(crate) fn probe(&mut self, native: bool) {
            self.settings.prefs.muted = native;
            self.open = if native {
                |id| Ok(Box::new(Silent(device::Sink::open(id)?)))
            } else {
                |_| Ok(Box::new(Clock))
            };
        }
        pub(crate) fn set_gain(&mut self, percent: u8) {
            self.settings.prefs.volume = percent;
            self.apply();
        }
        pub(crate) fn observe(&self) -> Option<Reading> {
            assert!(self.note.is_empty(), "{}", self.note);
            let state = self.live.as_ref()?.control.state.lock().unwrap();
            let (picture, image) = state.picture()?;
            Some(Reading {
                sample: state.sample()?,
                picture,
                peak: state.input_peak,
                output: state.output_peak,
                lag: state.lag_ms?,
                size: image.size,
                centre: image.pixels[image.size[0] * (image.size[1] / 2) + image.size[0] / 2]
                    .to_array(),
            })
        }
    }
    fn control() -> Control {
        Control {
            policy: Policy {
                tap: Tap::Monitor,
                reconnect: false,
                open: |_| Ok(Box::new(Clock)),
            },
            running: true.into(),
            gain: 40.into(),
            resume_after_ms: 0.into(),
            socket: Default::default(),
            state: Default::default(),
        }
    }
    #[test]
    fn old_blocks_cannot_become_audible_after_an_unmute() {
        let c = control();
        c.volume(0);
        assert_eq!(c.gain_for(40), 0);
        c.volume(31);
        let boundary = c.resume_after_ms.load(Ordering::Acquire);
        assert!(boundary > 0);
        assert_eq!(c.gain_for(boundary - 1), 0);
        assert_eq!(c.gain_for(boundary), 0);
        assert_eq!(c.gain_for(boundary + 1), 31);
        c.volume(21);
        assert_eq!(c.gain_for(boundary + 1), 21);
    }
    #[test]
    fn a_cold_device_does_not_age_the_first_monitor_packet() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = String::new();
            BufReader::new(&socket).read_line(&mut request).unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&request).unwrap()["command"],
                "monitor_feed"
            );
            let header = json!({"monitor":VERSION,"session_id":"local","canvas":Canvas::Landscape,
                "rate":RATE,"block_samples":SAMPLES,"loopback":null});
            writeln!(socket, "{header}").unwrap();
            let captured = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64;
            socket
                .write_all(&orange_program::monitor_feed::encode(
                    0,
                    captured,
                    &[1000; SAMPLES],
                    &[],
                ))
                .unwrap();
        });
        let mut c = control();
        c.policy.open = |_| {
            // A cold audio endpoint can take longer than the stale-block limit.
            std::thread::sleep(Duration::from_millis(330));
            Ok(Box::new(Clock))
        };
        let _ = play(
            addr,
            "key",
            "local",
            Canvas::Landscape,
            "",
            &c,
            &egui::Context::default(),
        );
        server.join().unwrap();
        let view = c.state.lock().unwrap();
        assert_eq!(view.input_peak, 1000);
        assert_eq!(view.output_peak, 400);
        assert!(view.clock.is_some());
    }

    #[test]
    fn invalid_session_loopback_conflict_and_stale_packets_do_not_play() {
        use std::net::TcpListener;
        for issue in [
            "session",
            "feedback",
            "stale",
            "wrong_tap",
            "missing_tap",
            "old_epoch",
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let worker = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&socket).read_line(&mut line).unwrap();
                let request: Value = serde_json::from_str(&line).unwrap();
                assert_eq!(request["command"], "monitor_feed");
                assert_eq!(request["session_id"], "expected");
                assert_eq!(request["token"], "local-test");
                let session = if issue == "session" {
                    "stale"
                } else {
                    "expected"
                };
                let loopback = (issue == "feedback").then_some("SYNTHETIC-output");
                let mut reply = json!({"monitor":VERSION,"session_id":session,"canvas":Canvas::Landscape,"rate":RATE,"block_samples":SAMPLES,"loopback":loopback});
                if issue == "wrong_tap" {
                    reply["tap"] = json!(Tap::Stream);
                }
                if issue == "old_epoch" {
                    reply["tap"] = json!(Tap::Recording { run: 1, epoch: 2 });
                }
                writeln!(socket, "{reply}").unwrap();
                if issue == "stale" {
                    socket
                        .write_all(&orange_program::monitor_feed::encode(
                            0,
                            1,
                            &[1000; SAMPLES],
                            &[],
                        ))
                        .unwrap();
                }
            });
            let mut c = control();
            if matches!(issue, "wrong_tap" | "missing_tap" | "old_epoch") {
                c.policy.tap = Tap::Recording { run: 1, epoch: 3 };
            }
            let err = play(
                addr,
                "local-test",
                "expected",
                Canvas::Landscape,
                "",
                &c,
                &egui::Context::default(),
            )
            .unwrap_err()
            .to_string();
            worker.join().unwrap();
            assert!(
                err.contains(match issue {
                    "session" | "wrong_tap" | "missing_tap" | "old_epoch" => "本场监听",
                    "feedback" => "回声",
                    _ => "过期",
                }),
                "{issue}: {err}"
            );
            let view = c.state.lock().unwrap();
            assert_eq!(view.output_peak, 0);
            assert!(view.clock.is_none() && view.pictures.is_empty());
        }
    }
    #[test]
    fn clocked_pictures_cannot_escape_a_cut_or_cover() {
        let mut s = json!({"source":"publishing","session_id":"own",
            "standby":{"active":false,"pending":false,"sample_48k":500},
            "scene":{"version":1,"sample_48k":600}});
        assert!(!current_picture(&s, 599));
        assert!(current_picture(&s, 600));
        s["scene"]["capture_cover"] = json!({"pending":true,"sample_48k":621});
        assert!(!current_picture(&s, 630));
        s["scene"]["capture_cover"]["pending"] = false.into();
        assert!(!current_picture(&s, 620));
        assert!(current_picture(&s, 621));
        s["scene"]["capture_cover"] = Value::Null;
        s["standby"]["pending"] = true.into();
        assert!(!current_picture(&s, 700));
        s["standby"]["pending"] = false.into();
        s["standby"]["active"] = true.into();
        assert!(!current_picture(&s, 700));
        s["standby"]["active"] = false.into();
        s["session_id"] = Value::Null;
        assert!(!eligible(&s));
    }
    #[test]
    fn mute_and_question_never_change_the_saved_local_level() {
        let mut p = Player::default();
        assert!(!p.active());
        p.set_gain(57);
        p.question(true);
        assert_eq!(p.gain(), 0);
        p.question(false);
        assert_eq!(p.gain(), 57);
        p.settings.prefs.muted = true;
        p.question(true);
        p.question(false);
        assert_eq!(p.gain(), 0);
        p.quiet_on_question = false;
        p.settings.prefs.muted = false;
        p.question(true);
        assert_eq!(p.gain(), 57);
    }
}

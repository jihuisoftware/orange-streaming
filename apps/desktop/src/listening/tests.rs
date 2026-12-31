use super::*;
use crate::room::RoomStore;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::path::PathBuf;

// Optional endpoint-loopback verification. Accumulate only level statistics;
// no microphone, system audio recording or PCM file is used.
#[derive(Default)]
struct Energy {
    sum: f64,
    count: u64,
    peak: f64,
}
struct Meter {
    levels: Arc<Mutex<Energy>>,
    _stream: cpal::Stream,
}
impl Meter {
    fn open() -> Self {
        let device = cpal::default_host()
            .default_output_device()
            .expect("default render endpoint");
        let format = device.default_output_config().unwrap();
        let levels = Arc::new(Mutex::new(Energy::default()));
        fn stream<T: cpal::SizedSample + Copy>(
            d: &cpal::Device,
            config: &cpal::StreamConfig,
            levels: Arc<Mutex<Energy>>,
        ) -> cpal::Stream
        where
            f32: cpal::FromSample<T>,
        {
            d.build_input_stream(
                config,
                move |input: &[T], _| {
                    let mut energy = levels.lock().unwrap();
                    for &s in input {
                        let v = f64::from(<f32 as cpal::FromSample<T>>::from_sample_(s));
                        energy.sum += v * v;
                        energy.count += 1;
                        energy.peak = energy.peak.max(v.abs());
                    }
                },
                |error| eprintln!("loopback meter: {error}"),
                None,
            )
            .unwrap()
        }
        let config = format.config();
        let output = match format.sample_format() {
            cpal::SampleFormat::F32 => stream::<f32>(&device, &config, levels.clone()),
            cpal::SampleFormat::I16 => stream::<i16>(&device, &config, levels.clone()),
            cpal::SampleFormat::I32 => stream::<i32>(&device, &config, levels.clone()),
            other => panic!("unsupported loopback format {other:?}"),
        };
        output.play().unwrap();
        Self {
            levels,
            _stream: output,
        }
    }
    fn reset(&self) {
        *self.levels.lock().unwrap() = Energy::default();
    }
    fn snapshot(&self) -> Value {
        let e = self.levels.lock().unwrap();
        json!({"rms":(e.sum/e.count.max(1) as f64).sqrt(),"peak":e.peak,"samples":e.count})
    }
}
struct Trial {
    viewport: egui::Vec2,
    panel: Panel,
    settings: Settings,
    db: RoomStore,
    ctx: egui::Context,
    session: String,
    canvas: Canvas,
}
impl Trial {
    fn draw(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.viewport)),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    self.panel.show(
                        ui,
                        &self.db,
                        &mut self.settings,
                        &self.session,
                        self.canvas,
                        &serde_json::Value::Null,
                    );
                });
            },
        )
    }
    fn click(&mut self, label: &str) {
        self.draw(vec![]);
        let p = self
            .draw(vec![])
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.job.text == label
                {
                    let rect = t.visual_bounding_rect().intersect(s.clip_rect);
                    return rect.is_positive().then(|| rect.center());
                }
                None
            })
            .unwrap_or_else(|| panic!("missing visible control {label}"));
        let button = |pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.draw(vec![egui::Event::PointerMoved(p), button(true)]);
        self.draw(vec![button(false)]);
    }
    fn wait(&mut self, check: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(12);
        loop {
            self.draw(vec![]);
            if check(self) {
                return;
            }
            assert!(
                Instant::now() < end,
                "waiting for monitor: {:?}",
                self.panel
                    .live
                    .as_ref()
                    .map(|l| l.control.state.lock().unwrap().status.clone())
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn command(&self, mut cmd: Value) -> Value {
        cmd["token"] = self.panel.token.clone().into();
        cmd["session_id"] = self.session.clone().into();
        let mut socket = TcpStream::connect(self.panel.addr).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        writeln!(socket, "{cmd}").unwrap();
        let mut line = String::new();
        BufReader::new(socket).read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
    fn phrase(&mut self, turn: &str, meter: &Option<Meter>) -> Value {
        let text = "欢迎来到橘子动物工作室。现在听一段相同的节目声音。";
        if let Some(m) = meter {
            m.reset();
        }
        let ack = self.command(json!({"command":"speak","request_id":turn,"text":text}));
        let generation = ack["generation"].as_u64().expect("announcement accepted");
        let until = Instant::now() + Duration::from_secs(24);
        let (mut source_peak, mut gain_peak) = (0, 0);
        let mut deltas = vec![];
        let mut next = Instant::now();
        let cue = loop {
            self.draw(vec![]);
            {
                let state = self
                    .panel
                    .live
                    .as_ref()
                    .unwrap()
                    .control
                    .state
                    .lock()
                    .unwrap();
                source_peak = source_peak.max(state.input_peak);
                gain_peak = gain_peak.max(state.output_peak);
                if let Some((stamp, _)) = &self.panel.texture
                    && let Some(clock) = state.sample()
                {
                    deltas.push(clock.abs_diff(*stamp));
                }
            }
            if Instant::now() >= next {
                let snapshot = self.command(json!({"command":"snapshot"}));
                if snapshot["cue"]["generation"] == generation
                    && snapshot["cue"]["state"] == "finished"
                {
                    break snapshot["cue"].clone();
                }
                assert_ne!(snapshot["cue"]["state"], "failed", "{snapshot}");
                next = Instant::now() + Duration::from_millis(100);
            }
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(15));
        };
        std::thread::sleep(Duration::from_millis(180));
        assert!(source_peak > 1000 && deltas.len() > 30);
        assert_eq!(
            gain_peak,
            (u32::from(source_peak) * u32::from(self.settings.prefs.gain()) / 100) as u16
        );
        deltas.sort_unstable();
        let p95 = deltas[(deltas.len() - 1) * 95 / 100] as f64 / 48.;
        assert!(p95 <= 100., "device clock to displayed image P95 {p95} ms");
        eprintln!("{turn}: peak {source_peak} -> {gain_peak}, picture P95 {p95:.2}ms");
        json!({"turn":turn,"volume_percent":self.settings.prefs.gain(),"start":cue["start_sample_48k"],"samples":cue["samples"],
            "source_peak":source_peak,"device_buffer_peak":gain_peak,"picture_clock_p95_ms":p95,"observations":deltas.len(),
            "endpoint_loopback":meter.as_ref().map(Meter::snapshot)})
    }
}
#[test]
#[ignore = "run with installed media worker, temporary room profile and real Windows playback device"]
fn native_local_monitor_follows_device_clock() {
    let dir = PathBuf::from(std::env::var_os("ORANGE_TEST_LISTEN_DIR").unwrap());
    let addr = std::env::var("ORANGE_TEST_LISTEN_ADDR")
        .unwrap()
        .parse()
        .unwrap();
    let token = std::env::var("ORANGE_TEST_LISTEN_TOKEN").unwrap();
    let session = std::env::var("ORANGE_TEST_LISTEN_SESSION").unwrap();
    let db = RoomStore::open().unwrap();
    let prefs = Prefs {
        muted: true,
        volume: 16,
        ..Default::default()
    };
    db.save_monitor(&prefs).unwrap();
    let (id, label) = {
        let sink = device::Sink::open("").unwrap();
        (sink.id.clone(), sink.label.clone())
    };
    let mut t = Trial {
        viewport: egui::vec2(1300., 1000.),
        panel: Panel::new(addr, token),
        settings: Settings::new(db.monitor_prefs().unwrap()),
        db,
        ctx: egui::Context::default(),
        session,
        canvas: Canvas::Landscape,
    };
    t.wait(|t| t.settings.devices.iter().any(|(key, _)| key == &id));
    t.click("系统默认输出");
    t.click(&label);
    assert_eq!(
        RoomStore::open().unwrap().monitor_prefs().unwrap().device,
        id
    );
    let meter =
        (std::env::var("ORANGE_TEST_MONITOR_LOOPBACK").as_deref() == Ok("1")).then(Meter::open);
    t.click("开启节目监听");
    t.wait(|t| t.panel.texture.is_some());
    let muted = t.phrase("monitor-muted", &meter);
    t.click("监听静音");
    assert!(!t.db.monitor_prefs().unwrap().muted);
    let audible = t.phrase("monitor-audible", &meter);
    t.click("16");
    t.draw(vec![egui::Event::Text("8".into())]);
    t.draw(vec![egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }]);
    assert_eq!(t.db.monitor_prefs().unwrap().volume, 8);
    let quieter = t.phrase("monitor-quieter", &meter);
    t.viewport = egui::vec2(265., 900.);
    t.ctx.set_pixels_per_point(2.);
    t.draw(vec![]);
    let frame = t.draw(vec![]);
    let tex_id = t.panel.texture.as_ref().unwrap().1.id();
    let primitives = t.ctx.tessellate(frame.shapes, frame.pixels_per_point);
    let bounds = primitives
        .iter()
        .find_map(|s| {
            if let egui::epaint::Primitive::Mesh(m) = &s.primitive
                && m.texture_id == tex_id
            {
                return Some(m.calc_bounds());
            }
            None
        })
        .expect("scaled programme image");
    assert!(
        bounds.min.x >= 0. && bounds.max.x <= t.viewport.x + 1. && bounds.width() < 320.,
        "bounds={bounds:?}, viewport={:?}, content={:?}, scale={}",
        t.viewport,
        t.ctx.content_rect(),
        frame.pixels_per_point
    );
    assert!((bounds.width() / bounds.height() - 16. / 9.).abs() < 0.02);
    t.viewport = egui::vec2(1300., 1000.);
    t.ctx.set_pixels_per_point(1.);
    if meter.is_some() {
        let heard = audible["endpoint_loopback"]["rms"].as_f64().unwrap();
        let quiet = muted["endpoint_loopback"]["rms"].as_f64().unwrap();
        assert!(
            heard > 0.00005 && heard > 5. * quiet,
            "output loopback RMS muted={quiet}, enabled={heard}"
        );
    }
    let old = t.panel.texture.as_ref().unwrap().0;
    t.panel
        .live
        .as_ref()
        .unwrap()
        .control
        .socket
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .shutdown(Shutdown::Both)
        .unwrap();
    t.wait(|t| {
        t.panel.texture.as_ref().is_some_and(|(s, _)| *s > old)
            && t.panel
                .live
                .as_ref()
                .unwrap()
                .control
                .state
                .lock()
                .unwrap()
                .connections
                >= 2
    });
    t.canvas = Canvas::Portrait;
    t.wait(|t| {
        t.panel
            .texture
            .as_ref()
            .is_some_and(|(_, tex)| tex.size() == [180, 320])
    });
    t.click("关闭节目监听");
    t.settings.prefs.device = "nonexistent-test-render-endpoint".into();
    t.settings.prefs.label = "断开的验收设备".into();
    t.click("开启节目监听");
    t.wait(|t| {
        t.panel
            .live
            .as_ref()
            .unwrap()
            .control
            .state
            .lock()
            .unwrap()
            .status
            .contains("设备不可用")
            && t.panel.texture.is_none()
    });
    t.click("断开的验收设备");
    t.click("系统默认输出");
    t.wait(|t| t.panel.texture.is_some());
    t.click("关闭节目监听");
    assert!(!t.panel.active());
    std::fs::write(dir.join("desktop-monitor.json"),serde_json::to_vec_pretty(&json!({
            "device":label,"muted":muted,"audible":audible,"quieter":quieter,"reconnected":true,"landscape":[320,180],"portrait":[180,320],
            "scaled_layout":{"width_points":265,"pixels_per_point":frame.pixels_per_point,"image_points":[bounds.width(),bounds.height()]},
        "missing_endpoint_rejected":true,"default_restored":true
    })).unwrap()).unwrap();
}

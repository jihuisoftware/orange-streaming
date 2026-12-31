//! Exercise the same independent studio manager used by the UI. Use only
//! explicitly configured disposable roots and loopback test receivers.
use super::*;
mod arrangement;
#[cfg(any(windows, target_os = "macos"))]
mod audience_poll;
mod automatic;
mod background;
pub(crate) mod board;
mod clean;
mod cropping;
mod curtain;
mod deferred;
#[cfg(any(windows, target_os = "macos"))]
mod fanout;
mod host;
mod layer_reuse;
#[cfg(any(windows, target_os = "macos"))]
mod listening;
#[cfg(any(windows, target_os = "macos"))]
mod media_fade;
mod passthrough;
mod placement;
mod preload;
mod publish;
mod rooms;
mod rotation;
#[cfg(windows)]
mod saved;
#[cfg(any(windows, target_os = "macos"))]
mod scene_cards;
mod seeking;
mod timed;
use orange_program::scene::transition::Effect;
use orange_program::scene::{Deck, ImageStore};
use std::{
    fs,
    net::TcpListener,
    process::{Child, Command, Stdio},
    thread,
    time::Instant,
};

fn editor(root: &std::path::Path) -> Editor {
    let mut deck = Deck::default();
    deck.scenes[0].tone = true;
    Editor::with_assets(deck, Ok(ImageStore::new(root))).independent()
}
pub(super) fn destination(addr: &str, canvas: Canvas) -> Destination {
    Destination {
        platform: Platform::Custom,
        server: format!("rtmp://{addr}/live"),
        key: "studio-check".into(),
        canvas,
        ..Default::default()
    }
}
#[test]
fn preflight_displays_only_the_configured_audio_paths() {
    use orange_program::preflight::{AudioBus, AudioPlan};
    let mut report: Report = serde_json::from_value(json!({"checks":[]})).unwrap();
    assert!(report.audio.is_none());
    report.audio = Some(AudioPlan {
        stream: Some(AudioBus {
            microphone: true,
            media: vec![3],
            ..Default::default()
        }),
        recording: None,
        monitor: AudioBus {
            system: true,
            ..Default::default()
        },
    });
    let context = egui::Context::default();
    let paint = |report: &Report| {
        let output = context.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| audio_plan(ui, report));
        });
        output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let labels = paint(&report);
    for expected in [
        "开场声音去向",
        "推流 · 麦克风、媒体 #3",
        "录像 · 未启用",
        "监听（开启后） · 系统声音",
    ] {
        assert!(labels.iter().any(|s| s == expected), "{labels:?}");
    }
    report.audio = None;
    assert!(!paint(&report).iter().any(|s| s.contains("麦克风")));
}

#[test]
fn output_review_is_bound_to_scene_profile_and_destinations() {
    let temp = tempfile::tempdir().unwrap();
    let mut editor = editor(temp.path());
    let mut panel = Panel::new(&mut editor).unwrap();
    assert!(panel.config(&editor, &nonce().unwrap()).is_err());
    panel.recording = Some(default_recording(temp.path().into()));
    let first = panel.config(&editor, &nonce().unwrap()).unwrap();
    assert!(first["destinations"].as_array().unwrap().is_empty());
    assert!(first["scene_host"].is_null());
    panel.profile.encoder = Some("1".repeat(32));
    let specified = panel.config(&editor, &nonce().unwrap()).unwrap();
    assert_eq!(specified["video"]["encoder"], "1".repeat(32));
    assert_ne!(first["video"], specified["video"]);
    panel.profile.encoder = None;
    let (_, rx) = mpsc::channel();
    let mut report = Report::default();
    report.add("编码器", Status::Pass, "测试");
    panel.review = Some(Review {
        rx,
        frozen: first,
        report: Some(report),
    });
    panel
        .destinations
        .push(destination("127.0.0.1:30000", Canvas::Landscape));
    assert!(panel.confirm(&editor, &Default::default()).is_err());
    assert!(!panel.busy());
    panel
        .destinations
        .push(destination("127.0.0.1:30000", Canvas::Portrait));
    assert!(panel.config(&editor, &nonce().unwrap()).is_err());
    panel.destinations.pop();
    editor.demo_audio();
    assert!(panel.config(&editor, &nonce().unwrap()).is_err());
}

pub(crate) fn path(name: &str) -> PathBuf {
    std::env::var_os(name)
        .expect("isolated native test environment")
        .into()
}
pub(super) fn prepare(case: &str) -> (PathBuf, Editor, Panel) {
    let dir = path("ORANGE_OUTPUT_TEST_HOME").join(case);
    fs::create_dir(&dir).unwrap();
    let mut editor = editor(&dir);
    let mut p = Panel::new(&mut editor).unwrap();
    p.exe = path("ORANGE_TEST_MEDIA_WORKER");
    if let Ok(id) = std::env::var("ORANGE_TEST_HARDWARE_ENCODER") {
        let selected = worker::encoders(&p.exe)
            .unwrap()
            .into_iter()
            .find(|e| e.id == id && e.name.starts_with("硬件 · "))
            .expect("selected hardware encoder missing");
        println!("Testing {}", selected.name);
        p.profile.encoder = Some(selected.id);
    }
    p.recording = Some(default_recording(dir.clone()));
    (dir, editor, p)
}
pub(super) fn wait(run: &worker::Run, test: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let state = run.state();
        assert!(
            state.result.is_none(),
            "worker ended {:?} {:?}",
            state.result,
            state.note
        );
        let s = state.snapshot;
        if test(&s) {
            return s;
        }
        assert!(Instant::now() < end, "worker state {s} {:?}", state.note);
        thread::sleep(Duration::from_millis(50));
    }
}
pub(super) fn stop(p: &mut Panel) {
    let run = p.active.take().unwrap();
    run.stop();
    let end = Instant::now() + Duration::from_secs(30);
    while run.state().result.is_none() {
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(run.state().result, Some(Ok(())));
}
pub(super) fn begin(p: &mut Panel, editor: &Editor) {
    let ctx = egui::Context::default();
    p.check(editor, &ctx).unwrap();
    let review = p.review.as_mut().unwrap();
    let report = review
        .rx
        .recv_timeout(Duration::from_secs(45))
        .unwrap()
        .unwrap();
    assert!(report.ready(), "{report:?}");
    if std::env::var_os("ORANGE_TEST_HARDWARE_ENCODER").is_some() {
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.label == "编码器" && c.detail.contains("硬件编码已通过多帧检查"))
        );
    }
    assert!(
        !serde_json::to_string(&report)
            .unwrap()
            .contains("studio-check")
    );
    review.report = Some(report);
    p.confirm(editor, &ctx).unwrap();
}
pub(crate) fn movies(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|f| f.extension().is_some_and(|x| x == "mp4"))
        .collect();
    files.sort();
    files
}
fn reviewed(frozen: Value) -> Review {
    let mut report = Report::default();
    report.add("编码器", Status::Pass, "测试");
    Review {
        frozen,
        rx: mpsc::channel().1,
        report: Some(report),
    }
}

#[test]
fn recording_rehearsal_excludes_targets_and_invalidates_both_confirmations() {
    let tmp = tempfile::tempdir().unwrap();
    let mut editor = editor(tmp.path());
    let mut panel = Panel::new(&mut editor).unwrap();
    panel.open = true;
    let addr = "127.0.0.1:30008";
    panel.destinations.push(destination(addr, Canvas::Portrait));
    panel
        .destinations
        .push(destination("127.0.0.1:30009", Canvas::Landscape));
    for external in [false, true] {
        panel.external = external;
        panel.review = Some(reviewed(panel.config(&editor, &nonce().unwrap()).unwrap()));
        preload::click(&mut panel, &mut editor, "仅录不推，保留目标");
        assert!(panel.review.is_none() && panel.rehearsing());
        assert!(panel.config(&editor, &nonce().unwrap()).is_err());
        panel.recording = Some(default_recording(tmp.path().into()));
        let frozen = panel.config(&editor, &nonce().unwrap()).unwrap();
        assert_eq!(frozen["destinations"], json!([]));
        assert!(!frozen.to_string().contains("studio-check"));
        assert!(!frozen.to_string().contains(addr));
        assert!(!panel.has_canvas(Canvas::Portrait));
        assert_eq!(frozen["recording"]["canvas"].is_null(), external);
        panel.review = Some(reviewed(frozen));
        panel.recording.as_mut().unwrap().keep_recent = Some(4);
        preload::click(&mut panel, &mut editor, "恢复推流设置");
        assert!(!panel.rehearsing());
        assert!(panel.review.is_none());
        assert!(panel.recording.take().unwrap().keep_recent.is_none());
        assert_eq!(panel.destinations.len(), 2);
        assert_eq!(panel.destinations[0].key, "studio-check");
        assert_eq!(panel.destinations[0].canvas, Canvas::Portrait);
        assert!(panel.confirm(&editor, &egui::Context::default()).is_err());
    }
}

#[test]
#[ignore = "test bars, temporary recording, a passive socket and a local native receiver"]
fn only_record_then_restore_requires_a_fresh_launch() {
    let (dir, mut editor, mut panel) = prepare("only-record");
    let (inbox, mut receiver_editor, mut receiver) = prepare("only-record-receiver");
    receiver.external = true;
    receiver.room_id = 2;
    receiver.open = true;
    let relay_gate = TcpListener::bind("127.0.0.1:0").unwrap();
    relay_gate.set_nonblocking(true).unwrap();
    receiver.destinations.push(destination(
        &relay_gate.local_addr().unwrap().to_string(),
        Canvas::Landscape,
    ));
    preload::click(&mut receiver, &mut receiver_editor, "仅录不推，保留目标");
    let mut config = receiver
        .config(&receiver_editor, &nonce().unwrap())
        .unwrap();
    assert_eq!(config["destinations"], json!([]));
    assert!(!config.to_string().contains("studio-check"));
    panel.open = true;
    let gate = TcpListener::bind("127.0.0.1:0").unwrap();
    gate.set_nonblocking(true).unwrap();
    let addr = gate.local_addr().unwrap().to_string();
    config["listen"] = json!(addr);
    let mut target = destination(&addr, Canvas::Portrait);
    target.key = config["stream_key"].as_str().unwrap().to_owned();
    panel.destinations.push(target);
    preload::click(&mut panel, &mut editor, "仅录不推，保留目标");
    preload::click(&mut panel, &mut editor, "检查本场设置");
    let review = panel.review.as_mut().unwrap();
    if review.report.is_none() {
        review.report = Some(
            review
                .rx
                .recv_timeout(Duration::from_secs(45))
                .unwrap()
                .unwrap(),
        );
    }
    assert!(review.report.as_ref().unwrap().ready());
    assert_eq!(review.frozen["destinations"], json!([]));
    let estimate = review
        .report
        .as_ref()
        .unwrap()
        .capacity
        .unwrap()
        .estimate(60, 0)
        .unwrap();
    assert_eq!(estimate.network_kbps, 0);
    assert_eq!(estimate.total_kbps, 0);
    assert_eq!(estimate.recording_bytes, Some(1_168_200_000));
    let plan = review.report.as_ref().unwrap().audio.as_ref().unwrap();
    assert!(plan.stream.is_none() && plan.recording.as_ref().unwrap().tone && plan.monitor.tone);
    assert!(
        !review
            .frozen
            .to_string()
            .contains(config["stream_key"].as_str().unwrap())
    );
    preload::click(&mut panel, &mut editor, "确认仅录像排练");
    let state = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 6100
    });
    assert_eq!(state["destinations"], json!([]));
    stop(&mut panel);
    let first = state["session_id"].as_str().unwrap();
    let record = orange_sessions::record(&background::root(), 1, first).unwrap();
    assert!(record.trial.is_none());
    let live_resources: orange_program::resources::Minute =
        serde_json::from_value(state["resources"].clone()).unwrap();
    assert!(live_resources.valid() && live_resources.rss_bytes.is_some_and(|n| n > 0));
    let last = record.resources.last().unwrap();
    assert!(
        last.valid()
            && last.elapsed_ms >= live_resources.elapsed_ms
            && last.peak_rss_bytes.is_some()
    );
    assert!(
        record
            .resources
            .iter()
            .any(|r| r.cpu_us > 0 && r.measured_ms > 0)
    );
    assert!(
        record.outputs.is_empty() && record.recordings.len() == 1 && record.recordings[0].complete
    );
    let sample = movies(&dir).remove(0);
    let sync = orange_capture::player::measure_sync(&sample, |_| true).unwrap();
    assert!(sync.abs_p95_ms <= 100. && sync.pairs.len() >= 5 && sync.missing == 0);
    assert!(panel.rehearsing());
    preload::click(&mut panel, &mut editor, "恢复推流设置");
    assert!(!panel.busy() && panel.review.is_none() && !panel.rehearsing());
    assert_eq!(
        gate.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    drop(gate);
    receiver.active =
        Some(worker::Run::start(receiver.exe.clone(), config, egui::Context::default()).unwrap());
    wait(receiver.active.as_ref().unwrap(), |s| s["source"] == "idle");
    begin(&mut panel, &editor);
    let live = wait(panel.active.as_ref().unwrap(), |s| {
        s["destinations"][0]["state"] == "sending"
            && capacity::Rates::snapshot(s).measured == 1
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 3300
    });
    assert_ne!(live["session_id"], first);
    let rates = capacity::Rates::snapshot(&live);
    assert_eq!((rates.enabled, rates.measured, rates.network), (1, 1, 0));
    assert!(rates.total > 0);
    assert_eq!(live["destinations"][0]["loopback"], true);
    wait(receiver.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 7400
    });
    stop(&mut panel);
    let received = wait(receiver.active.as_ref().unwrap(), |s| {
        s["source"] == "idle" && s["ingest"]["connections"] == 1
    });
    assert!(received["ingest"]["video_packets"].as_u64().unwrap() >= 60);
    assert_eq!(received["ingest"]["end"], "publisher");
    stop(&mut receiver);
    assert_eq!(
        relay_gate.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let received_log = orange_sessions::record(
        &background::root(),
        2,
        received["session_id"].as_str().unwrap(),
    )
    .unwrap();
    assert!(
        received_log
            .events
            .iter()
            .any(|(_, _, kind, note)| kind == "ingest_end" && note == "上游已发送结束指令")
    );
    assert!(
        received_log.outputs.is_empty()
            && received_log.recordings.len() == 1
            && received_log.recordings[0].complete
    );
    let mut clips = movies(&inbox);
    assert_eq!(clips.len(), 1);
    let captured = clips.remove(0);
    let info = orange_program::recording::recovery::inspect(&captured).unwrap();
    assert!(info.indexed && info.frames >= 125 && info.audio_packets > 200);
    let actual = orange_capture::player::measure_sync(&captured, |_| true).unwrap();
    assert!(actual.pairs.len() >= 5 && actual.abs_p95_ms <= 100. && actual.missing == 0);
    let second =
        orange_sessions::record(&background::root(), 1, live["session_id"].as_str().unwrap())
            .unwrap();
    assert_eq!(second.outputs.len(), 1);
    let review = second.trial.as_ref().unwrap();
    assert_eq!(review.lanes.len(), 1);
    assert!(review.pairs.is_empty());
    let live_ms = review.lanes[0].coverage.duration_ms;
    assert!(live_ms > 0);
    let target = &second.outputs[0];
    assert_eq!(target.canvas, "portrait");
    assert_eq!(target.connections.total, 1);
    assert_eq!(target.retries, 0);
    assert!(target.bytes > 0);
    assert!(
        second
            .events
            .iter()
            .any(|(_, id, kind, note)| id == &target.id
                && kind == "publish_end"
                && note == "本机已写出结束指令")
    );
    let result = json!({"version":env!("CARGO_PKG_VERSION"),"connections_before_confirmation":0,"forwarded_while_record_only":0,
        "publisher_stop_received":true,"live_progress_ms":live_ms,
        "rehearsal_resources":last,
        "estimated_recording_bytes_per_hour":estimate.recording_bytes,
        "measured_media_kbps":rates.total,"non_loopback_kbps":rates.network,
        "pairs":sync.pairs.len(),"abs_p95_ms":sync.abs_p95_ms,"live_bytes":target.bytes,"live_connections":target.connections.total,"live_canvas":target.canvas,
        "receiver_frames":info.frames,"receiver_audio":info.audio_packets,
        "receiver_pairs":actual.pairs.len(),"receiver_abs_p95_ms":actual.abs_p95_ms});
    fs::write(
        dir.join("result.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
    println!("Rehearsal {result}");
}

#[test]
#[ignore = "native worker in an isolated empty profile, test bars only"]
fn independent_local_recording() {
    let (dir, editor, mut panel) = prepare("local");
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let s = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 6500
    });
    assert!(s["destinations"].as_array().unwrap().is_empty());
    let rec = s["recording"]["run"].clone();
    run.send(json!({"command":"pause_recording","paused":true,"expected_run":rec}));
    wait(run, |s| s["recording"]["state"] == "paused");
    thread::sleep(Duration::from_millis(400));
    run.send(json!({"command":"pause_recording","paused":false,"expected_run":rec}));
    let end = wait(run, |s| {
        s["recording"]["parts"].as_u64().unwrap_or(0) >= 2
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 9000
    });
    stop(&mut panel);
    let files = movies(&dir);
    assert_eq!(files.len(), 2);
    let report = orange_capture::player::measure_sync(&files[0], |_| true).unwrap();
    assert!(report.abs_p95_ms <= 100. && report.pairs.len() >= 4);
    fs::write(
        dir.join("sync.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!(
        "Recorded {:?}, duration {}, {} observations, P95 {} ms",
        files,
        end["recording"]["duration_ms"],
        report.pairs.len(),
        report.abs_p95_ms
    );
}

pub(crate) struct Receiver(Child);
impl Drop for Receiver {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
pub(crate) fn listen(dir: &std::path::Path, addr: &str, name: &str) -> Receiver {
    let tool = path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    Receiver(
        Command::new(tool)
            .args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "warning",
                "-listen",
                "1",
                "-analyzeduration",
                "200000",
                "-probesize",
                "262144",
                "-i",
                &format!("rtmp://{addr}/live/studio-check"),
                "-map",
                "0:v:0",
                "-map",
                "0:a:0",
                "-c",
                "copy",
                "-flush_packets",
                "1",
                "-f",
                "flv",
                "-n",
            ])
            .arg(dir.join(format!("{name}.flv")))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(fs::File::create(dir.join(format!("{name}.log"))).unwrap())
            .spawn()
            .unwrap(),
    )
}
pub(crate) fn finish(r: &mut Receiver) {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(s) = r.0.try_wait().unwrap() {
            assert!(s.success());
            break;
        }
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(50));
    }
}
fn monitor_frame(
    dir: &std::path::Path,
    run: &worker::Run,
    canvas: Canvas,
    name: &str,
    bars: bool,
) -> u64 {
    run.preview(Some(canvas));
    let state = wait(run, |s| {
        monitor::valid_sample(s, canvas, monitor::now()).is_some()
    });
    let sample = state["preview"]["sample_48k"].as_u64().unwrap();
    let img = monitor::image(&state, canvas).unwrap();
    let [r, g, b, _] = img.get_pixel(img.width() * 3 / 16, img.height() / 3).0;
    assert_eq!(
        r > 165 && g > 165 && b < 85,
        bars,
        "{name} at {sample} RGB {r} {g} {b}"
    );
    img.save(dir.join(format!("monitor-{name}.png"))).unwrap();
    sample
}
fn press(panel: &mut Panel, editor: &mut Editor, key: egui::Key, allow_take: bool) {
    let ctx = egui::Context::default();
    let _ = ctx.run(
        egui::RawInput {
            focused: true,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280., 1100.),
            )),
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ctx| {
            let docked = panel.dock(ctx, editor, allow_take);
            egui::CentralPanel::default().show(ctx, |ui| {
                if !docked {
                    panel.show(ui, editor, allow_take);
                }
            });
        },
    );
}
#[test]
fn emergency_cover_never_resumes_output_or_toggles_a_pending_request() {
    let mut s = json!({"standby":{"active":false,"pending":false,"revision":6}});
    assert_eq!(
        cover_command(&s),
        Some(json!({"command":"set_standby","expected":6,"active":true}))
    );
    s["standby"]["pending"] = json!(true);
    assert!(cover_command(&s).is_none());
    s["standby"] = json!({"active":true,"pending":false,"revision":7});
    assert!(cover_command(&s).is_none());
    assert!(cover_command(&Value::Null).is_none());
}
#[test]
#[ignore = "two controlled RTMP loopback listeners, no platform or device"]
fn independent_dual_output() {
    let (dir, mut editor, mut panel) = prepare("dual");
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|p| p.local_addr().unwrap().to_string());
    drop(ports);
    panel.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    panel.profile.rate = Rate::Fps30;
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 2500
            && capacity::Rates::snapshot(s).measured == 2
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|o| o["state"] == "sending"))
    });
    let rates = capacity::Rates::snapshot(&initial);
    assert_eq!((rates.enabled, rates.measured, rates.network), (2, 2, 0));
    let measured: u64 = initial["destinations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["quality"]["media_kbps"].as_u64().unwrap())
        .sum();
    assert_eq!(rates.total, measured);
    assert!(measured > 0);
    let wide_at = monitor_frame(&dir, run, Canvas::Landscape, "wide", true);
    let tall_at = monitor_frame(&dir, run, Canvas::Portrait, "tall", true);
    assert!(tall_at >= wide_at);
    panel.open = false;
    press(&mut panel, &mut editor, egui::Key::F6, true);
    assert!(panel.open);
    let run = panel.active.as_ref().unwrap();
    let covered = wait(run, |s| {
        s["standby"]["active"] == true && s["standby"]["pending"] == false
    });
    let standby_at = monitor_frame(&dir, run, Canvas::Portrait, "covered", false);
    assert!(standby_at >= covered["standby"]["sample_48k"].as_u64().unwrap());
    thread::sleep(Duration::from_millis(1400));
    run.send(json!({"command":"set_standby","active":false,"expected":covered["standby"]["revision"],"scene_version":covered["scene"]["version"]}));
    let restored = wait(run, |s| {
        s["standby"]["active"] == false && s["standby"]["pending"] == false
    });
    let restored_at = monitor_frame(&dir, run, Canvas::Landscape, "restored", true);
    assert!(restored_at >= restored["standby"]["sample_48k"].as_u64().unwrap());
    thread::sleep(Duration::from_millis(900));
    let mut deck = Deck::default();
    deck.selected = 2;
    let mut next = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    panel.transition = crate::relay::transitions::Panel::configured(Effect::Dissolve, 600);
    preload::click(&mut panel, &mut next, "预载预览素材");
    let staged = preload::ready(panel.active.as_ref().unwrap());
    assert_eq!(staged["scene"]["id"], 1);
    assert_eq!(
        staged["destinations"][0]["connection"],
        initial["destinations"][0]["connection"]
    );
    press(&mut panel, &mut editor, egui::Key::F9, true);
    press(&mut panel, &mut next, egui::Key::F9, false);
    thread::sleep(Duration::from_millis(450));
    let held = panel.active.as_ref().unwrap().state().snapshot;
    assert_eq!(held["scene"]["id"], 1);
    assert_eq!(held["scene"]["pending"], false);
    assert_eq!(held["scene"]["preload"]["ready"], true);
    press(&mut panel, &mut next, egui::Key::F9, true);
    let run = panel.active.as_ref().unwrap();
    let cut = wait(run, |s| {
        s["scene"]["id"] == 2 && s["scene"]["pending"] == false
    });
    assert!(cut["scene"]["preload"].is_null());
    assert_eq!(cut["scene"]["version"], 1);
    let cut_at = monitor_frame(&dir, run, Canvas::Landscape, "cut", false);
    assert!(cut_at >= cut["scene"]["sample_48k"].as_u64().unwrap());
    run.preview(None);
    wait(run, |s| s["preview"].is_null());
    thread::sleep(Duration::from_millis(1200));
    // A scripted observation on the loopback receiver must not be copied
    // to the new connection or counted as a platform viewing result.
    let request_id = nonce().unwrap();
    run.send(json!({"command":"viewer_check","check":{
        "request_id":request_id,"destination":"target-2",
        "connection":initial["destinations"][1]["connection"],
        "receiver":"controlled_receiver","picture":true,"sound":true
    }}));
    let checked = wait(run, |s| {
        s["destinations"][1]["viewing"][0]["check"]["request_id"] == request_id
    });
    let routes = watch::routes(&checked);
    assert_eq!(routes[1].observations.len(), 1);
    assert!(routes.iter().all(|r| r.status == watch::Status::Pending));
    assert!(dashboard::headline(&checked).0.contains("待核验 2"));
    run.send(json!({"command":"set_enabled","id":"target-2","enabled":false}));
    let disabled = wait(run, |s| {
        s["destinations"][1]["enabled"] == false && s["destinations"][0]["state"] == "sending"
    });
    assert_eq!(watch::routes(&disabled)[1].status, watch::Status::Disabled);
    let after_disable = capacity::Rates::snapshot(&disabled);
    assert_eq!(
        (
            after_disable.enabled,
            after_disable.measured,
            after_disable.network
        ),
        (1, 1, 0)
    );
    assert_eq!(
        disabled["destinations"][0]["quality"]["media_kbps"],
        after_disable.total
    );
    assert!(dashboard::headline(&disabled).0.contains("待核验 1"));
    finish(&mut tall);
    let mut back = listen(&dir, &b, "reconnected");
    thread::sleep(Duration::from_millis(500));
    run.send(json!({"command":"set_enabled","id":"target-2","enabled":true}));
    let resumed = wait(run, |s| {
        s["destinations"][1]["state"] == "sending"
            && s["destinations"][1]["connection"] != initial["destinations"][1]["connection"]
    });
    assert!(resumed["destinations"][1]["viewing"].is_null());
    assert!(dashboard::headline(&resumed).0.contains("待核验 2"));
    assert!(watch::routes(&resumed)[1].observations.is_empty());
    preload::click(&mut panel, &mut next, "停止录像，继续推流");
    preload::click(&mut panel, &mut next, "取消停录");
    preload::click(&mut panel, &mut next, "停止录像，继续推流");
    preload::click(&mut panel, &mut next, "确认停止录像");
    let run = panel.active.as_ref().unwrap();
    let stopped = wait(run, |s| {
        s["recording"]["state"] == "stopped" && s["recording"]["can_restart"] == true
    });
    panel.record_live.select(
        stopped["session_id"].as_str().unwrap(),
        stopped["recording"]["run"].as_u64().unwrap(),
        dir.clone(),
        Some(Canvas::Portrait),
    );
    preload::click(&mut panel, &mut next, "检查录像目录");
    panel.record_live.wait_for_check();
    assert_eq!(
        panel.active.as_ref().unwrap().state().snapshot["recording"]["state"],
        "stopped"
    );
    preload::click(&mut panel, &mut next, "确认开始录像");
    let run = panel.active.as_ref().unwrap();
    let restarted = wait(run, |s| {
        s["recording"]["state"] == "recording"
            && s["recording"]["canvas"] == "portrait"
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 1800
    });
    assert_eq!(restarted["recording"]["run"], 2);
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut back);
    assert_eq!(movies(&dir).len(), 2);
    let session = initial["session_id"].as_str().unwrap();
    let log = orange_sessions::record(&background::root(), 1, session).unwrap();
    assert_eq!(log.lost, 0);
    assert_eq!(log.outputs.len(), 2);
    let review = log.trial.as_ref().unwrap();
    assert_eq!(review.pairs.len(), 1);
    let pair = &review.pairs[0];
    assert!(pair.loopback && !pair.distinct_labels);
    assert_eq!(pair.overlap.periods, 2);
    assert!(pair.overlap.longest_ms < pair.overlap.duration_ms);
    let av = pair.av_overlap.as_ref().unwrap();
    assert_eq!(av.periods, 2);
    assert!(av.longest_ms < av.duration_ms);
    let changed = review.lanes.iter().find(|l| l.id == "target-2").unwrap();
    assert_eq!(
        (changed.connections, changed.unchecked, changed.controlled),
        (2, 2, 1)
    );
    let mut connections = vec![];
    for output in &log.outputs {
        let summary = &output.connections;
        let tall = output.id == "target-2";
        assert_eq!(summary.total, if tall { 2 } else { 1 });
        assert_eq!(summary.unchecked, summary.total);
        let links = &summary.recent;
        assert!(
            links
                .iter()
                .all(|l| l.first_report_ms.is_some() && l.closed_ms.is_some())
        );
        assert_eq!(
            links.iter().map(|l| l.media_bytes).sum::<u64>(),
            output.bytes
        );
        assert!(links[0].controlled.is_none());
        if tall {
            assert_eq!(
                links[0].connection,
                resumed["destinations"][1]["connection"].as_i64().unwrap()
            );
            assert_eq!(
                links[1].connection,
                initial["destinations"][1]["connection"].as_i64().unwrap()
            );
            assert!(
                links[1]
                    .controlled
                    .as_ref()
                    .is_some_and(|c| c.picture && c.sound)
            );
        }
        connections.push(json!({"canvas":output.canvas,"transmissions":links}));
    }
    let mut bytes = vec![];
    orange_sessions::export(&background::root(), 1, session, &mut bytes).unwrap();
    let diagnostics = String::from_utf8(bytes).unwrap();
    for sensitive in [request_id.as_str(), "studio-check", "127.0.0.1", "target-2"] {
        assert!(!diagnostics.contains(sensitive));
    }
    assert_eq!(
        diagnostics
            .lines()
            .filter(
                |line| serde_json::from_str::<Value>(line).unwrap()["type"] == "output_connection"
            )
            .count(),
        3
    );
    let rows: Vec<Value> = diagnostics
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(rows[0]["viewer_confirmation"], "unverified");
    let saved = rows.iter().find(|r| r["type"] == "send_review").unwrap();
    assert_eq!(saved["stats"]["pairs"][0]["overlap"], json!(pair.overlap));
    assert_eq!(saved["stats"]["pairs"][0]["left"], "output-1");
    assert_eq!(saved["stats"]["pairs"][0]["av_overlap"], json!(av));
    println!("Connection history {}", json!(connections));
    let healthy = &initial["destinations"][0]["connection"];
    assert!(healthy.is_number());
    for s in [
        &covered, &restored, &cut, &disabled, &resumed, &stopped, &restarted,
    ] {
        assert_eq!(&s["destinations"][0]["connection"], healthy);
        assert_eq!(s["destinations"][0]["quality"]["skipped_frames"], 0);
    }
    let evidence = json!({"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"version":env!("CARGO_PKG_VERSION"),
        "measured_media_kbps":rates.total,"non_loopback_kbps":rates.network,"after_disable_kbps":after_disable.total,
        "monitor":{"wide":wide_at,"tall":tall_at,"covered":standby_at,"restored":restored_at,"cut":cut_at},
        "loopback":true,"send_review":review,"fps":30,"cover":covered["standby"]["sample_48k"],"restore":restored["standby"]["sample_48k"],
        "cut":cut["scene"]["sample_48k"],"wide":healthy,"tall":initial["destinations"][1]["connection"],
        "resumed":resumed["destinations"][1]["connection"],"second_recording":restarted["recording"]["canvas"]});
    println!("{evidence}");
    fs::write(
        dir.join("result.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
}
#[cfg(any(windows, target_os = "macos"))]
#[test]
#[ignore = "force-stop one isolated test-pattern recorder and recover its file"]
fn interrupted_studio_history_and_copy() {
    let (dir, editor, panel) = prepare("interrupted");
    let id = nonce().unwrap();
    let cfg = panel.config(&editor, &id).unwrap();
    worker::lose_process(&panel.exe, &cfg, true).unwrap();
    let mut files = movies(&dir);
    assert_eq!(files.len(), 1);
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    let profile = if cfg!(windows) {
        home.join("Orange Streaming/SceneStudio")
    } else {
        home.join("Library/Application Support/Orange Streaming/SceneStudio")
    };
    crate::history::tests::recover_interrupted(&profile, &id, &files.remove(0));
}

#[test]
#[ignore = "isolated local worker and owner-loss test"]
fn independent_owner_loss() {
    let (dir, editor, panel) = prepare("owner");
    let cfg = panel.config(&editor, &nonce().unwrap()).unwrap();
    worker::release_owner(&panel.exe, &cfg).unwrap();
    assert_eq!(movies(&dir).len(), 1);
    let bytes = fs::read(&movies(&dir)[0]).unwrap();
    assert!(bytes.windows(4).any(|b| b == b"moov") && bytes.windows(4).any(|b| b == b"moof"));
}

#[test]
#[ignore = "isolated local worker, image and video bundle with transparent actor"]
fn independent_portable_assets() {
    let (dir, editor, mut panel) = prepare("assets");
    #[cfg(windows)]
    let profile = path("ORANGE_OUTPUT_TEST_HOME").join("Orange Streaming/SceneStudio");
    #[cfg(target_os = "macos")]
    let profile = path("ORANGE_OUTPUT_TEST_HOME")
        .join("Library/Application Support/Orange Streaming/SceneStudio");
    #[cfg(not(any(windows, target_os = "macos")))]
    let profile = dir.clone();
    let mut cfg = panel.config(&editor, &nonce().unwrap()).unwrap();
    let mut scene = ImageStore::new(&profile)
        .import_scene_from(
            &include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/templates/OrangeLive.orange-scene"
            ))[..],
        )
        .unwrap();
    let duck = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    scene
        .add(orange_program::scene::Input::Avatar {
            digest: duck.content_digest().unwrap().into(),
        })
        .unwrap();
    scene.layers.last_mut().unwrap().landscape.bounds = orange_program::scene::Rect {
        x: 50,
        y: 650,
        w: 175,
        h: 300,
    };
    cfg["scene"] = json!(scene);
    cfg["scene_host"] = json!({"asset":duck,"name":"小橘"});
    panel.active = Some(worker::Run::start(panel.exe.clone(), cfg, Default::default()).unwrap());
    let run = panel.active.as_ref().unwrap();
    let s = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 3000
            && s["scene"]["renderer_pid"].is_number()
    });
    assert_eq!(s["scene"]["media"].as_array().unwrap().len(), 1);
    stop(&mut panel);
    assert_eq!(movies(&dir).len(), 1);
}

#[test]
#[ignore = "packaged studio worker, isolated profile, synthetic input and FFmpeg"]
fn local_backup_image_is_checked_frozen_and_recorded() {
    use orange_program::scene::{Input, Scene};
    let (dir, mut editor, mut panel) = prepare("custom-backup");
    let profile = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(target_os = "macos") {
        "Library/Application Support/Orange Streaming/SceneStudio"
    } else {
        "Orange Streaming/SceneStudio"
    });
    let store = ImageStore::new(&profile);
    let mut backup = Scene::new(77, "独立备用".into());
    let image = dir.join("暂停图.png");
    image::RgbImage::from_pixel(180, 100, image::Rgb([33, 41, 191]))
        .save(&image)
        .unwrap();
    backup
        .add(Input::Image {
            digest: store.import_file(&image).unwrap(),
            stretch: true,
        })
        .unwrap();
    let old = panel.config(&editor, &nonce().unwrap()).unwrap();
    assert!(old.get("local_backup").is_none());
    let (_, rx) = mpsc::channel();
    let mut report = Report::default();
    report.add("test", Status::Pass, "ok");
    panel.review = Some(Review {
        rx,
        frozen: old,
        report: Some(report),
    });
    panel.backup.selected = Some(orange_program::standby::silent_copy(&backup).unwrap());
    assert!(panel.confirm(&editor, &Default::default()).is_err() && !panel.busy());
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1300
    });
    press(&mut panel, &mut editor, egui::Key::F6, true);
    let run = panel.active.as_ref().unwrap();
    run.preview(Some(Canvas::Landscape));
    let s = wait(run, |s| {
        backup::can_resume(s).is_some()
            && monitor::valid_sample(s, Canvas::Landscape, monitor::now()).is_some()
    });
    assert_eq!(s["standby"]["local_backup"], "独立备用");
    assert_eq!(s["standby"]["backup_missing"], false);
    let preview = monitor::image(&s, Canvas::Landscape).unwrap();
    assert!(preview.get_pixel(160, 90)[2] > 145);
    let (rev, version) = backup::can_resume(&s).unwrap();
    thread::sleep(Duration::from_millis(1100));
    let mut replacement = Scene::new(78, "绿色备用".into());
    replacement.background = [25, 185, 28];
    run.send(json!({"command":"replace_backup","expected":rev,"backup":{"mode":"scene","scene":replacement}}));
    let changed = wait(run, |s| backup::can_resume(s) == Some((rev + 1, version)));
    assert_eq!(changed["standby"]["local_backup"], "绿色备用");
    thread::sleep(Duration::from_millis(1100));
    let rev = rev + 1;
    run.send(
        json!({"command":"set_standby","active":false,"expected":rev,"scene_version":version}),
    );
    let off = wait(run, |s| {
        s["standby"]["active"] == false && s["standby"]["pending"] == false
    });
    thread::sleep(Duration::from_millis(1250));
    stop(&mut panel);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let decoded =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-v", "error", "-nostdin", "-xerror", "-i"])
            .arg(&files[0])
            .args([
                "-an",
                "-vf",
                "scale=64:36:flags=area",
                "-fps_mode",
                "passthrough",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "-",
            ])
            .output()
            .unwrap();
    assert!(decoded.status.success());
    let start = (s["standby"]["sample_48k"].as_u64().unwrap() / 1920) as usize;
    let middle = (changed["standby"]["sample_48k"].as_u64().unwrap() / 1920) as usize;
    let end = (off["standby"]["sample_48k"].as_u64().unwrap() / 1920) as usize;
    let frames = decoded.stdout.as_chunks::<6912>().0;
    assert!(start > 15 && end > start + 20 && frames.len() > end + 15);
    for (i, frame) in frames.iter().enumerate() {
        let blue = frame
            .as_chunks::<3>()
            .0
            .iter()
            .all(|p| p[0] < 75 && p[1] < 85 && p[2] > 145);
        let green = frame
            .as_chunks::<3>()
            .0
            .iter()
            .all(|p| p[0] < 70 && p[1] > 145 && p[2] < 70);
        assert_eq!(blue, (start..middle).contains(&i), "frame {i}");
        assert_eq!(green, (middle..end).contains(&i), "frame {i}");
    }
    eprintln!(
        "Frozen backup on [{start},{middle}) then replacement until {end}, {} frames decoded",
        frames.len()
    );
}

#[test]
#[ignore = "uses disposable independent studio recording directory and native workers"]
fn local_recording_review() {
    recording_still_trial(false);
}

#[test]
#[ignore = "disposable portrait recording directory and native workers"]
fn portrait_recording_still_review() {
    recording_still_trial(true);
}

fn recording_still_trial(portrait: bool) {
    use crate::history::review::tests::playback;
    use orange_program::recording::recovery::inspect;
    let (dir, editor, mut panel) = prepare(if portrait {
        "portrait-review"
    } else {
        "review"
    });
    if portrait {
        panel.profile.rate = Rate::Fps30;
        panel.recording.as_mut().unwrap().canvas = Some(Canvas::Portrait);
    }
    let recording = panel.recording.as_mut().unwrap();
    recording.container = Container::Flv;
    recording.segment_seconds = 60;
    begin(&mut panel, &editor);
    let state = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 7200
    });
    stop(&mut panel);
    let path = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.extension().is_some_and(|ext| ext == "flv"))
        .unwrap();
    let before = fs::read(&path).unwrap();
    let input = inspect(&path).unwrap();
    let profile = dir.parent().unwrap().join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let copy = crate::history::tests::convert_recording(
        &profile,
        state["session_id"].as_str().unwrap(),
        &path,
    );
    let result = inspect(&copy).unwrap();
    assert_eq!(input.frames, result.frames);
    assert_eq!(input.audio_packets, result.audio_packets);
    let report = playback(&copy, Some(&dir));
    assert_eq!(before, fs::read(&path).unwrap());
    let playback = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"original_preserved":true,
        "frames":input.frames,"audio_packets":input.audio_packets,"copy_registered":true,"playback":report});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&playback).unwrap(),
    )
    .unwrap();
    println!("{playback}");
}

#[test]
fn storage_policy_changes_invalidate_preflight_for_native_and_relay() {
    for external in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let mut editor = editor(tmp.path());
        let mut panel = Panel::new(&mut editor).unwrap();
        panel.external = external;
        panel.recording = Some(default_recording(tmp.path().into()));
        let frozen = panel.config(&editor, &nonce().unwrap()).unwrap();
        assert!(frozen["recording"]["keep_recent"].is_null());
        assert_eq!(frozen["recording"]["reserve_mib"], 128);
        let (_, rx) = mpsc::channel();
        let mut report = Report::default();
        report.add("录像目录", Status::Pass, "测试");
        panel.review = Some(Review {
            rx,
            frozen,
            report: Some(report),
        });
        panel.recording.as_mut().unwrap().reserve_mib = 1024;
        assert!(panel.confirm(&editor, &Default::default()).is_err());
        assert!(!panel.busy());
    }
}

#[cfg(windows)]
#[test]
#[ignore = "isolated native worker with generated recordings in an empty test folder"]
fn docked_recording_and_rolling_retention() {
    let (dir, mut editor, mut panel) = prepare("retention");
    let sentinel = dir.join("unrelated.mp4");
    fs::write(&sentinel, b"unrelated").unwrap();
    let rec = panel.recording.as_mut().unwrap();
    rec.segment_seconds = 2;
    rec.reserve_mib = 1024;
    rec.keep_recent = Some(2);
    panel.open = true;
    begin(&mut panel, &editor);
    assert_eq!(panel.recording.as_ref().unwrap().keep_recent, None);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        s["recording"]["duration_ms"]
            .as_u64()
            .is_some_and(|ms| ms > 900)
    });
    assert_eq!(initial["recording"]["reserve_mib"], 1024);
    assert_eq!(initial["recording"]["keep_recent"], 2);
    let id = initial["session_id"].as_str().unwrap().to_owned();
    let ctx = egui::Context::default();
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1120., 740.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::TopBottomPanel::top("live-toolbar").show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| panel.toolbar(ui));
                });
                assert!(panel.dock(ctx, &mut editor, true));
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| editor.edit(ui, |_| Ok(())));
                });
            },
        )
        .shapes
        .into_iter()
        .filter_map(|shape| match shape.shape {
            egui::Shape::Text(t) => {
                let r = t.visual_bounding_rect().intersect(shape.clip_rect);
                r.is_positive().then(|| (t.galley.job.text.clone(), r))
            }
            _ => None,
        })
        .collect::<std::collections::BTreeMap<_, _>>()
    };
    draw(vec![]);
    std::thread::sleep(Duration::from_millis(350));
    let labels = draw(vec![]);
    assert!(labels["节目监看"].left() > labels["场景预览"].right());
    assert!(labels.keys().any(|s| s.starts_with("切到预览")));
    assert!(labels.keys().any(|s| s.starts_with("录像中 00:")));
    let mut click = |name: &str| {
        let pos = draw(vec![])[name].center();
        for pressed in [true, false] {
            draw(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
    };
    click("结束本场");
    click("继续播出");
    assert!(!panel.ending);
    assert!(!panel.active.as_ref().unwrap().stopping());
    let state = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["expired"].as_u64().unwrap_or(0) >= 1
    });
    assert_eq!(state["recording"]["retention_failed"], false);
    thread::sleep(Duration::from_millis(850));
    stop(&mut panel);
    assert_eq!(fs::read(&sentinel).unwrap(), b"unrelated");
    let home = path("ORANGE_OUTPUT_TEST_HOME").join("Orange Streaming/SceneStudio");
    let history = orange_sessions::record(&home, 1, &id).unwrap();
    let expired = history.recordings.iter().filter(|r| r.expired).count();
    assert!(expired >= 1);
    assert_eq!(history.recordings.len() - expired, 2);
    for r in &history.recordings {
        let file = std::path::Path::new(&r.path);
        assert_eq!(file.exists(), !r.expired);
        if !r.expired {
            let info = orange_program::recording::recovery::inspect(file).unwrap();
            assert!(info.indexed && info.frames > 0 && info.audio_packets > 0);
        }
    }
    crate::history::tests::inspect_session_recordings(&home, &id, expired);
    assert_eq!(movies(&dir).len(), 3);
    println!(
        "Docked monitor, preview and take visible, end cancelled, {expired} expired, 2 retained, unrelated file unchanged"
    );
}

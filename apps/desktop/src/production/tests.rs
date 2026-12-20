//! Exercise the same independent studio manager used by the UI. Use only
//! explicitly configured disposable roots and loopback test receivers.
use super::*;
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
fn destination(addr: &str, canvas: Canvas) -> Destination {
    Destination {
        server: format!("rtmp://{addr}/live"),
        key: "studio-check".into(),
        canvas,
    }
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

fn path(name: &str) -> PathBuf {
    std::env::var_os(name)
        .expect("isolated native test environment")
        .into()
}
fn prepare(case: &str) -> (PathBuf, Editor, Panel) {
    let dir = path("ORANGE_OUTPUT_TEST_HOME").join(case);
    fs::create_dir(&dir).unwrap();
    let mut editor = editor(&dir);
    let mut p = Panel::new(&mut editor).unwrap();
    p.exe = path("ORANGE_TEST_MEDIA_WORKER");
    p.recording = Some(default_recording(dir.clone()));
    (dir, editor, p)
}
fn wait(run: &worker::Run, test: impl Fn(&Value) -> bool) -> Value {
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
fn stop(p: &mut Panel) {
    let run = p.active.take().unwrap();
    run.stop();
    let end = Instant::now() + Duration::from_secs(30);
    while run.state().result.is_none() {
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(run.state().result, Some(Ok(())));
}
fn begin(p: &mut Panel, editor: &Editor) {
    let ctx = egui::Context::default();
    p.check(editor, &ctx).unwrap();
    let review = p.review.as_mut().unwrap();
    let report = review
        .rx
        .recv_timeout(Duration::from_secs(45))
        .unwrap()
        .unwrap();
    assert!(report.ready(), "{report:?}");
    assert!(
        !serde_json::to_string(&report)
            .unwrap()
            .contains("studio-check")
    );
    review.report = Some(report);
    p.confirm(editor, &ctx).unwrap();
}
fn movies(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|f| f.extension().is_some_and(|x| x == "mp4"))
        .collect();
    files.sort();
    files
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

struct Receiver(Child);
impl Drop for Receiver {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn listen(dir: &std::path::Path, addr: &str, name: &str) -> Receiver {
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
fn finish(r: &mut Receiver) {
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
#[test]
#[ignore = "two controlled RTMP loopback listeners, no platform or device"]
fn independent_dual_output() {
    let (dir, editor, mut panel) = prepare("dual");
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
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|o| o["state"] == "sending"))
    });
    let wide_at = monitor_frame(&dir, run, Canvas::Landscape, "wide", true);
    let tall_at = monitor_frame(&dir, run, Canvas::Portrait, "tall", true);
    assert!(tall_at >= wide_at);
    run.send(
        json!({"command":"set_standby","active":true,"expected":initial["standby"]["revision"]}),
    );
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
    let next = Deck::default().scenes[1].clone();
    run.send(
        json!({"command":"take_scene","expected":restored["scene"]["version"],"scene":next,
        "captures":{},"transition":Transition{effect:Effect::Dissolve,duration_ms:600}}),
    );
    let cut = wait(run, |s| {
        s["scene"]["id"] == 2 && s["scene"]["pending"] == false
    });
    let cut_at = monitor_frame(&dir, run, Canvas::Landscape, "cut", false);
    assert!(cut_at >= cut["scene"]["sample_48k"].as_u64().unwrap());
    run.preview(None);
    wait(run, |s| s["preview"].is_null());
    thread::sleep(Duration::from_millis(1200));
    run.send(json!({"command":"set_enabled","id":"target-2","enabled":false}));
    let disabled = wait(run, |s| {
        s["destinations"][1]["enabled"] == false && s["destinations"][0]["state"] == "sending"
    });
    finish(&mut tall);
    let mut back = listen(&dir, &b, "reconnected");
    thread::sleep(Duration::from_millis(500));
    run.send(json!({"command":"set_enabled","id":"target-2","enabled":true}));
    let resumed = wait(run, |s| {
        s["destinations"][1]["state"] == "sending"
            && s["destinations"][1]["connection"] != initial["destinations"][1]["connection"]
    });
    run.send(json!({"command":"stop_recording","expected_run":resumed["recording"]["run"]}));
    let stopped = wait(run, |s| {
        s["recording"]["state"] == "stopped" && s["recording"]["can_restart"] == true
    });
    let mut local = default_recording(dir.clone());
    local.canvas = Some(Canvas::Portrait);
    run.send(json!({"command":"start_recording","recording":local,"expected_run":stopped["recording"]["run"]}));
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
    let healthy = &initial["destinations"][0]["connection"];
    assert!(healthy.is_number());
    for s in [
        &covered, &restored, &cut, &disabled, &resumed, &stopped, &restarted,
    ] {
        assert_eq!(&s["destinations"][0]["connection"], healthy);
        assert_eq!(s["destinations"][0]["quality"]["skipped_frames"], 0);
    }
    let evidence = json!({"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"version":env!("CARGO_PKG_VERSION"),
        "monitor":{"wide":wide_at,"tall":tall_at,"covered":standby_at,"restored":restored_at,"cut":cut_at},
        "loopback":true,"fps":30,"cover":covered["standby"]["sample_48k"],"restore":restored["standby"]["sample_48k"],
        "cut":cut["scene"]["sample_48k"],"wide":healthy,"tall":initial["destinations"][1]["connection"],
        "resumed":resumed["destinations"][1]["connection"],"second_recording":restarted["recording"]["canvas"]});
    println!("{evidence}");
    fs::write(
        dir.join("result.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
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

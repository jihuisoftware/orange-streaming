//! Only the dedicated fixture window enters the recording. The two joins
//! intentionally occur while the source is black. One join omits a pause.
use super::*;
use orange_capture::player::SyncWindow;
use orange_program::scene::capture::health::Interval;

fn wait_for(addr: &str, ready: impl Fn(&Value) -> bool) {
    let end = Instant::now() + Duration::from_secs(12);
    loop {
        let s = admin(addr, json!({"command":"snapshot"}));
        let r = &s["recording"];
        assert_ne!(r["state"], "failed", "{r}");
        if ready(r) {
            return;
        }
        assert!(Instant::now() < end, "{r}");
        std::thread::sleep(Duration::from_millis(40));
    }
}

#[test]
#[ignore = "dedicated non-activating colour window, Windows Graphics Capture, MP4 and native decoder"]
fn inspect_black_capture_across_split_and_paused_recording() {
    for fps in [25u64, 30] {
        trial(fps);
    }
}

fn trial(fps: u64) {
    let window = TestWindow::open();
    let dir = tempfile::tempdir().unwrap();
    let mut scene = Deck::default().current().clone();
    scene
        .add(Input::Capture {
            standby_on_loss: false,
            source: Kind::Window,
            target: Some(window.target()),
            stretch: false,
        })
        .unwrap();
    scene.layers[1].landscape.bounds = Rect {
        x: 100,
        y: 100,
        w: 800,
        h: 800,
    };
    let id = "98760000333300004444000077770000";
    let executable = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")));
    let (mut worker, addr) = start_executable(
        &executable,
        dir.path(),
        json!([]),
        json!({
            "session":{"id":id,"room_id":1,"revision":1,"title":"test","actor_key":"scene"},
            "recording":{"directory":dir.path(),"canvas":"landscape","segment_seconds":60,"container":"mp4"},
            "video":{"rate":format!("fps{fps}")},
            "scene":scene,"captures":scene.bindings()
        }),
    );
    wait_colour(&addr, [220, 32, 32], false);
    let ready = |n: u64| {
        wait_for(&addr, |r| {
            r["parts"] == n
                && r["split"]["ready"] == true
                && r["segment_video_ms"].as_u64().unwrap_or(0) > 550
        })
    };
    ready(1);
    window.change(7);
    let black = wait_colour(&addr, [0, 0, 0], false);
    std::thread::sleep(Duration::from_millis(360));
    let split = admin(
        &addr,
        json!({"command":"split_recording","session_id":id,
        "edit":{"run":1,"part":1,"revision":0,"cancel":false,"keep_recent":null}}),
    );
    assert_eq!(split["split_revision"], 1, "{split}");
    ready(2);
    let pause = |paused: bool| {
        let answer = admin(
            &addr,
            json!({"command":"pause_recording","session_id":id,"expected_run":1,"paused":paused}),
        );
        assert!(answer["error"].is_null(), "{answer}");
    };
    pause(true);
    wait_for(&addr, |r| r["state"] == "paused");
    std::thread::sleep(Duration::from_millis(550));
    pause(false);
    ready(3);
    window.change(6);
    let clear = wait_colour(&addr, [220, 32, 32], false);
    std::thread::sleep(Duration::from_millis(380));
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":id}))["stopping"],
        true
    );
    wait_exit(&mut worker);

    let root = dir.path().join("Orange Streaming");
    let history = orange_sessions::record(&root, 1, id).unwrap();
    assert_eq!(history.recordings.len(), 3);
    let peak = history.capture.longest(Interval::Black).unwrap();
    let span = Interval::Black.span(peak).unwrap();
    assert!(span.start_48k <= black && black <= span.end_48k && span.end_48k < clear);
    let step = 48000 / fps;
    let mut parts = vec![];
    let mut next = 0;
    for (index, file) in history.recordings.iter().enumerate() {
        let clock = file.programme_clock().expect("missing native MP4 clock");
        assert_eq!(clock.step_48k, step);
        assert_eq!((clock.run, clock.part), (1, index as u32 + 1));
        if index == 2 {
            assert!(clock.first_48k >= next + 24000);
        } else {
            assert_eq!(clock.first_48k, next);
        }
        next = clock.last_48k + step;
        let overlap = clock.intersection(span, file.duration_ms).unwrap();
        let path = Path::new(&file.path);
        if let Some(out) = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE") {
            let copy = PathBuf::from(out).join(format!("clock-{fps}-{index}.mp4"));
            let mut target = std::fs::File::create_new(copy).unwrap();
            let copied =
                std::io::copy(&mut std::fs::File::open(path).unwrap(), &mut target).unwrap();
            assert_eq!(copied, file.bytes);
        }
        let video = packets(path, "v");
        assert_eq!(
            (clock.last_48k - clock.first_48k) / step + 1,
            video.len() as u64
        );
        let mut inspected = vec![];
        for sample in [overlap.start_48k, overlap.end_48k] {
            let center = clock.position(sample, true).unwrap();
            let window = SyncWindow::open(path, center, || true).unwrap();
            let (at, pixels) = window
                .frames
                .iter()
                .min_by_key(|(at, _)| at.abs_diff(center))
                .unwrap();
            assert!(at.abs_diff(center) <= 1, "{at} vs {center}");
            let pixel = pixels.get_pixel(pixels.width() / 2, pixels.height() / 2);
            assert!(pixel.0[..3].iter().all(|&v| v < 32), "{pixel:?}");
            inspected.push(*at);
        }
        parts.push(
            json!({"clock":clock,"frames":video.len(),"overlap":overlap,"inspected_48k":inspected}),
        );
    }
    let evidence = json!({"fps":fps,"span":span,"parts":parts});
    eprintln!("Recording clock evidence {evidence}");
    if let Some(out) = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE") {
        std::fs::write(
            PathBuf::from(out).join(format!("clock-{fps}.json")),
            serde_json::to_vec(&evidence).unwrap(),
        )
        .unwrap();
    }
}

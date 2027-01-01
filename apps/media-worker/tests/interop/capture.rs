//! Exercise only the test child window. No display enumeration or screen readback.
#[path = "capture/clock.rs"]
mod clock;
#[path = "capture/curtain.rs"]
mod curtain;
use super::pattern::{start_executable, wait_exit};
use super::*;
use base64::Engine;
use orange_program::scene::{
    Deck, Input, Rect,
    capture::{Kind, Target},
};
include!("../../../../tools/test-support/capture-window.rs");

fn red_preview(scene: &orange_program::scene::Scene, layer: u32) -> orange_capture::Inputs {
    let scope = orange_capture::Scope::new(CONTROL_KEY, super::profiles::worker());
    let mut draft = orange_capture::Inputs::default();
    draft.sync_in(scene.bindings(), Some(&scope));
    draft.wait_ready(Duration::from_secs(5)).unwrap();
    // A window handle and even a first WGC surface can precede the
    // compositor's first red paint. Review that paint before recording.
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let snapshot = draft.sample();
        if let Some(image) = snapshot.frames.get(&layer)
            && image.get_pixel(15, 15)[0] > 175
        {
            return draft;
        }
        assert!(
            Instant::now() < deadline,
            "initial red preview never arrived"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn wait_colour(addr: &str, expected: [u8; 3], missing: bool) -> u64 {
    let end = Instant::now() + Duration::from_secs(12);
    let mut observed = None;
    loop {
        let s = admin(
            addr,
            json!({"command":"snapshot","preview":true,"canvas":"landscape"}),
        );
        assert_ne!(s["source"], "failed", "{}", s["source_error"]);
        if s["scene"]["version"].is_u64()
            && let Some(jpeg) = s["preview"]["jpeg"].as_str()
        {
            let img = image::load_from_memory(
                &base64::engine::general_purpose::STANDARD
                    .decode(jpeg)
                    .unwrap(),
            )
            .unwrap()
            .to_rgb8();
            let colour = img.get_pixel(160, 90).0;
            let unavailable = s["scene"]["capture_issues"]["2"].is_string();
            observed = Some((colour, unavailable, s["preview"]["sample_48k"].as_u64()));
            if unavailable == missing
                && colour.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 30)
            {
                assert!(img.get_pixel(8, 12)[0] > 180);
                let sample = s["preview"]["sample_48k"].as_u64().unwrap();
                eprintln!(
                    "frame at {sample} samples: centre {colour:?}, unavailable={unavailable}"
                );
                return sample;
            }
        }
        assert!(
            Instant::now() < end,
            "expected {expected:?} missing={missing}, observed {observed:?}, capture status: {}",
            s["scene"]
        );
        std::thread::sleep(Duration::from_millis(60));
    }
}

#[test]
#[ignore = "opens a dedicated non-activating colour window, requires Windows Graphics Capture and FFmpeg"]
fn selected_window_resize_hide_restore_close_and_record() {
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
    let id = "11110000222200003333000044440000";
    let executable = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")));
    eprintln!("Capture worker: {}", executable.display());
    let (mut worker, addr) = start_executable(
        &executable,
        dir.path(),
        json!([]),
        json!({
            "session":{"id":id,"room_id":1,"revision":1,"title":"窗口采集验证","actor_key":"scene"},
            "recording":{"directory":dir.path(),"canvas":"landscape","segment_seconds":60},
            "scene":scene,"captures":scene.bindings()
        }),
    );
    let red = wait_colour(&addr, [220, 32, 32], false);
    let mut next = scene.clone();
    next.name = "测试窗口 · 切场后".into();
    next.layers[1].landscape.bounds.x = 50;
    let take = json!({"command":"take_scene","expected":0,"session_id":id,"scene":next,"captures":next.bindings()});
    for _ in 0..2 {
        let reply = admin(&addr, take.clone());
        assert_eq!(reply["accepted"], 1, "{reply}");
    }
    let end = Instant::now() + Duration::from_secs(4);
    loop {
        let s = admin(&addr, json!({"command":"snapshot"}));
        if s["scene"]["version"] == 1 {
            assert_eq!(
                s["scene"]["capture_sources"],
                json!([{"layer":2,"kind":"window"}])
            );
            assert!(!s.to_string().contains(CLASS));
            break;
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(40));
    }
    // Keep the surrounding programme visible while the raw source goes
    // black. This must never trigger availability loss or protection.
    window.change(7);
    let black = wait_colour(&addr, [0, 0, 0], false);
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let status = admin(&addr, json!({"command":"snapshot"}));
        let reading = &status["scene"]["capture_health"][0];
        let c = &reading["content"];
        if c["black_ms"].as_u64().unwrap_or_default() >= 3000 {
            assert_eq!(reading["available"], true);
            assert_eq!(c["near_black"], true);
            assert!(c["unchanged_ms"].as_u64().unwrap() >= 3000);
            eprintln!("Black input with visible programme background {c}");
            break;
        }
        assert!(Instant::now() < deadline, "missing black source {reading}");
        std::thread::sleep(Duration::from_millis(60));
    }
    window.change(6);
    let clear = wait_colour(&addr, [220, 32, 32], false);
    assert!(red < black && black < clear);
    let recovered = admin(&addr, json!({"command":"snapshot"}));
    let content = &recovered["scene"]["capture_health"][0]["content"];
    assert_eq!(content["near_black"], false);
    assert_eq!(content["black_ms"], 0);
    assert!(content["changes"].as_u64().unwrap() >= 2);
    window.change(1);
    let green = wait_colour(&addr, [40, 220, 40], false);
    for _ in 0..3 {
        window.change(4);
        wait_colour(&addr, [220, 32, 32], false);
        window.change(1);
        wait_colour(&addr, [40, 220, 40], false);
    }
    window.change(2);
    let hidden = wait_colour(&addr, [45, 52, 63], true);
    window.change(3);
    let restored = wait_colour(&addr, [40, 220, 40], false);
    // Change both pixels and extent while hidden. A stale green texture
    // from before the hide cannot satisfy the red-after-restore check.
    window.change(2);
    let hidden_again = wait_colour(&addr, [45, 52, 63], true);
    window.change(4);
    window.change(3);
    let small = wait_colour(&addr, [220, 32, 32], false);
    window.change(2);
    let third = wait_colour(&addr, [45, 52, 63], true);
    window.change(1);
    window.change(3);
    let large = wait_colour(&addr, [40, 220, 40], false);
    assert!(restored < hidden_again && hidden_again < small && small < third && third < large);
    drop(window);
    let closed = wait_colour(&addr, [45, 52, 63], true);
    assert!(red < green && green < hidden && hidden < restored && large < closed);
    let retry = admin(
        &addr,
        json!({"command":"take_scene","expected":1,"session_id":id,"scene":scene,"captures":scene.bindings()}),
    );
    assert!(retry["error"].is_string(), "{retry}");
    assert_eq!(
        admin(&addr, json!({"command":"snapshot"}))["scene"]["version"],
        1
    );
    let last = wait_colour(&addr, [45, 52, 63], true);
    assert!(last >= closed);
    let status = admin(&addr, json!({"command":"snapshot"}));
    let metrics = &status["scene"]["capture_health"][0];
    assert_eq!(metrics["layer"], 2);
    assert_eq!(metrics["kind"], "window");
    assert_eq!(metrics["available"], false);
    assert!(metrics["interruptions"].as_u64().unwrap() >= 4);
    assert_eq!(
        metrics["interruptions"].as_u64().unwrap(),
        metrics["recoveries"].as_u64().unwrap() + 1
    );
    assert!(metrics["resizes"].as_u64().unwrap() >= 6);
    assert!(!metrics.to_string().contains(CLASS));
    std::thread::sleep(Duration::from_millis(350));
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":id}))["stopping"],
        true
    );
    wait_exit(&mut worker);
    let history = orange_sessions::record(&dir.path().join("Orange Streaming"), 1, id).unwrap();
    let mut bytes = Vec::new();
    orange_sessions::export(&dir.path().join("Orange Streaming"), 1, id, &mut bytes).unwrap();
    let report = String::from_utf8(bytes).unwrap();
    let series = quality_events(&report);
    let exported: Vec<_> = report
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|row| row["type"] == "process_minute")
        .map(|row| row["stats"].clone())
        .collect();
    assert!(!exported.is_empty());
    assert_eq!(json!(exported), json!(history.resources));
    if let Some(root) = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE") {
        std::fs::write(
            PathBuf::from(root).join("window-resources.json"),
            serde_json::to_vec_pretty(&exported).unwrap(),
        )
        .unwrap();
    }
    assert_eq!(series.iter().filter(|e| e["change"] == "start").count(), 2);
    assert_eq!(series.iter().filter(|e| e["change"] == "end").count(), 2);
    let tail = series.last().unwrap();
    assert_eq!(tail["change"], "end");
    assert_eq!(tail["reading"]["interruptions"], metrics["interruptions"]);
    assert_eq!(tail["reading"]["content"], metrics["content"]);
    use orange_program::scene::capture::health::Interval;
    let peak = history.capture.longest(Interval::Black).unwrap();
    assert_eq!(peak, &history.capture.latest[0]);
    assert!(peak.valid_timing());
    let span = Interval::Black.span(peak).unwrap();
    assert!(red < span.start_48k && span.start_48k <= black);
    assert!(black <= span.end_48k && span.end_48k < clear);
    assert_eq!(tail["peaks"]["black"], json!(span));
    assert!(Interval::Unchanged.span(peak).is_some());
    assert!(Interval::Loss.span(peak).is_some());
    eprintln!("Window capture peaks {}", tail["peaks"]);
    assert!(metrics["content"]["longest_black_ms"].as_u64().unwrap() >= 3000);
    assert_eq!(metrics["content"]["unchanged_ms"], 0);
    assert_eq!(metrics["content"]["black_ms"], 0);
    assert_eq!(tail["reading"]["available"], false);
    assert!(tail["reading"]["current_loss_ms"].as_u64().unwrap() >= 250);
    if let Some(root) = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE") {
        let file = PathBuf::from(root).join("window-quality.json");
        std::fs::write(file, serde_json::to_vec_pretty(&series).unwrap()).unwrap();
    }
    assert_eq!(history.capture.series, 2);
    assert_eq!(history.capture.unfinished, 0);
    assert_eq!(history.capture.unreadable, 0);
    assert_eq!(
        history.capture.latest[0].reading.interruptions,
        metrics["interruptions"].as_u64().unwrap()
    );
    assert_eq!(history.recordings.len(), 1);
    let file = &history.recordings[0];
    let clock = file.programme_clock().expect("missing native FLV clock");
    assert_eq!(
        (clock.run, clock.part, clock.first_48k, clock.step_48k),
        (1, 1, 0, 1920)
    );
    assert_eq!(clock.intersection(span, file.duration_ms), Some(span));
    assert_eq!(clock.position(span.start_48k, false), Some(span.start_48k));
    let path = Path::new(&file.path);
    let video = packets(path, "v");
    assert_eq!(clock.last_48k, (video.len() as u64 - 1) * 1920);
    assert!(
        video
            .windows(2)
            .all(|p| (seconds(&p[1]) - seconds(&p[0]) - 0.04).abs() < 0.001)
    );
    let raw = decode(
        path,
        &[
            "-an",
            "-vf",
            "scale=16:16:flags=neighbor",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let frames = raw.as_chunks::<768>().0;
    assert_eq!(frames.len(), video.len());
    // Only this fixture has a single recording starting at zero, with
    // neither a capture delay nor a timed effect covering the centre.
    assert_eq!(span.start_48k % 1920, 0);
    assert_eq!(span.end_48k % 1920, 0);
    let first = (span.start_48k / 1920) as usize;
    let last = (span.end_48k / 1920) as usize;
    assert!(
        frames[first..=last]
            .iter()
            .all(|frame| frame[408..411].iter().all(|v| *v < 32))
    );
    eprintln!("Verified black interval in decoded frames {first} through {last}");
    for (sample, colour) in [
        (red, [220, 32, 32]),
        (black, [0, 0, 0]),
        (clear, [220, 32, 32]),
        (green, [40, 220, 40]),
        (hidden, [45, 52, 63]),
        (restored, [40, 220, 40]),
        (hidden_again, [45, 52, 63]),
        (small, [220, 32, 32]),
        (third, [45, 52, 63]),
        (large, [40, 220, 40]),
        (closed, [45, 52, 63]),
    ] {
        let frame = &frames[sample as usize / 1920];
        assert!(
            frame[408..411]
                .iter()
                .zip(colour)
                .all(|(a, b)| a.abs_diff(b) < 32)
        );
    }
    eprintln!("{} continuous decoded video frames", frames.len());
    if let Some(root) = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE") {
        let dest = PathBuf::from(root).join(format!(
            "window-{}-{}.flv",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::copy(path, &dest).unwrap();
        eprintln!("Window evidence: {}", dest.display());
    }
}

#[test]
#[ignore = "dedicated non-activating colour window, Windows Graphics Capture, two local FFmpeg receivers"]
fn protected_window_mutes_both_canvases_and_holds_until_manual_return() {
    protected_loss(false, false);
}
#[test]
#[ignore = "dedicated test window, silent backup clip and two local receivers"]
fn protected_window_uses_silent_loop_until_manual_return() {
    protected_loss(true, false);
}
#[test]
#[ignore = "dedicated non-activating test window, packaged worker and loopback RTMP"]
fn capture_size_lock_rejects_wrong_take_and_covers_before_delayed_frames() {
    protected_loss(false, true);
}

fn quality_events(report: &str) -> Vec<Value> {
    assert!(!report.contains(CLASS));
    let series = report
        .lines()
        .filter_map(|s| {
            let event = serde_json::from_str::<Value>(s).unwrap();
            event.get("video_input").cloned()
        })
        .collect::<Vec<_>>();
    assert!(!series.is_empty());
    assert!(
        series
            .windows(2)
            .all(|w| w[0]["sample_48k"].as_u64().unwrap() <= w[1]["sample_48k"].as_u64().unwrap())
    );
    for value in &series {
        let event: orange_program::scene::capture::health::Event =
            serde_json::from_value(value.clone()).unwrap();
        assert!(event.valid_timing());
        assert_eq!(event.reading.kind, Kind::Window);
        assert_eq!(event.reading.layer, 2);
        assert!(event.reading.available_polls <= event.reading.polls);
        assert!(event.reading.updates <= event.reading.available_polls);
        assert!(event.sample_48k >= event.start_48k);
        for field in [
            "handle",
            "class",
            "device",
            "instance_id",
            "process",
            "thread",
            "title",
            "target",
            "image",
            "pixels",
        ] {
            assert!(value["reading"].get(field).is_none());
        }
    }
    series
}
fn protected_loss(custom: bool, size_lock: bool) {
    use super::{
        profiles::{ID, config, finish, wait, worker},
        standby::{check_cover, evidence, switch},
    };
    use orange_program::{
        scene::{ImageStore, Scene},
        video::{Profile, Rate, Resolution},
    };
    let check = |file: &Path, duration: u64| check_cover(file, duration, custom);
    let window = TestWindow::open();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let data = root.join("Orange Streaming");
    let mut music = super::media::generate(&ImageStore::new(&data), root, "wav");
    music.repeat = true;
    let mut scene = Scene::new(6, "不导出的场景名称".into());
    scene.background = [223, 30, 28];
    scene.add(Input::Media { clip: music }).unwrap();
    scene
        .add(Input::Capture {
            source: Kind::Window,
            standby_on_loss: true,
            stretch: true,
            target: Some(window.target()),
        })
        .unwrap();
    // Only the portrait programme needs this window. Losing it must also protect landscape.
    scene.layers[1].landscape.visible = false;
    let mut preview = orange_capture::Inputs::default();
    let mut reviewed = [0; 2];
    let mut resized = [0; 2];
    if size_lock {
        // The OS can scale the requested window dimensions. Lock the exact
        // delivered frame from the shared preview, as the desk does.
        preview = red_preview(&scene, 2);
        let frame = preview.sample();
        let (w, h) = frame.frames[&2].dimensions();
        reviewed = [w, h];
        scene.layers[1].capture_size = Some(reviewed);
        scene.layers[1].video_delay_ms = 200;
        scene.layers[1].masks.push(Rect {
            x: 350,
            y: 350,
            w: 300,
            h: 300,
        });
    }
    let spec = Profile {
        resolution: Resolution::P540,
        rate: Rate::Fps30,
        bitrate_kbps: 1400,
        encoder: None,
    };
    let mut cfg = config(root, &spec);
    cfg["scene"] = json!(scene);
    cfg["captures"] = json!(scene.bindings());
    cfg["mix"] = json!({});
    cfg["recording"]["container"] = "mp4".into();
    cfg["recording"]["canvas"] = "portrait".into();
    if custom {
        let mut backup = Scene::new(9, "私有备用标题".into());
        backup.background = [18, 32, 180];
        let mut clip = super::media::generate(&ImageStore::new(&data), root, "mp4");
        clip.stretch = true;
        backup.add(Input::Media { clip }).unwrap();
        backup.layers[0].landscape.bounds = Rect {
            x: 100,
            y: 100,
            w: 800,
            h: 800,
        };
        backup.layers[0].portrait.bounds = Rect {
            x: 50,
            y: 100,
            w: 900,
            h: 800,
        };
        cfg["local_backup"] = json!(orange_program::standby::silent_copy(&backup).unwrap());
    }
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut sinks =
        [0, 1].map(|i| receiver(&format!("{}/check", servers[i]), root, &format!("net{i}")));
    let (mut process, addr) = start_executable(
        &worker(),
        root,
        json!([
            {"id":"wide","server":servers[0],"stream_key":"check","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"check","canvas":"portrait"}
        ]),
        cfg,
    );
    let live = wait(&addr, |s| {
        s["destinations"]
            .as_array()
            .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    assert_eq!(live["scene"]["capture_sources"][0]["standby_on_loss"], true);
    assert_eq!(live["standby"]["active"], false);
    if size_lock {
        assert_eq!(
            live["scene"]["capture_sources"][0]["capture_size"],
            json!(reviewed)
        );
        assert_eq!(
            live["scene"]["capture_instances"]["2"],
            preview.sample().instances[&2]
        );
        let mut wrong = scene.clone();
        wrong.id = 8;
        wrong.layers[1].capture_size = Some([reviewed[0] + 1, reviewed[1]]);
        let rejected = admin(
            &addr,
            json!({"command":"take_scene","session_id":ID,"expected":0,"scene":wrong,"captures":wrong.bindings()}),
        );
        assert!(
            rejected["error"].is_string() && rejected["accepted"].is_null(),
            "{rejected}"
        );
        let unchanged = admin(&addr, json!({"command":"snapshot"}));
        assert_eq!(unchanged["scene"]["version"], 0);
        assert_eq!(unchanged["standby"]["active"], false);
    }
    let (_, mut feed) = super::listening::subscribe(&addr, CONTROL_KEY, ID);
    use orange_program::monitor_feed::Block;
    for _ in 0..34 {
        assert!(
            Block::read(&mut feed)
                .unwrap()
                .pcm
                .iter()
                .any(|v| v.unsigned_abs() > 1000)
        );
    }
    let hide = Instant::now();
    window.change(if size_lock { 1 } else { 2 });
    let on = wait(&addr, |s| {
        s["standby"]["active"] == true
            && s["standby"]["pending"] == false
            && (!size_lock || s["scene"]["capture_health"][0]["problem"] == "size_mismatch")
    });
    let hide_ms = hide.elapsed().as_millis();
    if size_lock {
        let (w, h) = preview.sample().frames[&2].dimensions();
        resized = [w, h];
        assert_ne!(resized, reviewed);
    }
    assert_eq!(on["standby"]["custom_backup"], custom);
    assert_eq!(on["standby"]["backup_missing"], false);
    let start = on["standby"]["sample_48k"].as_u64().unwrap();
    let loss = json!({"scene":6,"layer":2,"source":"window"});
    assert_eq!(on["standby"]["blocked_by"], loss);
    assert_eq!(on["standby"]["trigger"], loss);
    assert!(on["scene"]["capture_issues"]["2"].is_string());
    assert_eq!(on["scene"]["capture_health"][0]["available"], false);
    if size_lock {
        assert_eq!(on["scene"]["capture_health"][0]["problem"], "size_mismatch");
        assert_eq!(
            on["scene"]["capture_issues"]["2"],
            orange_program::scene::capture::SIZE_CHANGED
        );
        assert!(on["scene"]["capture_delays"]["2"].is_null());
    } else {
        assert_eq!(on["scene"]["capture_health"][0]["problem"], "hidden");
    }
    assert!(!on.to_string().contains(CLASS));
    let restore = json!({"command":"set_standby","expected":1,"session_id":ID,"active":false,"scene_version":0});
    assert_eq!(
        admin(&addr, restore.clone())["error"],
        "protected source missing"
    );
    let mut silence = 0;
    let mut previous = None;
    for _ in 0..if custom { 103 } else { 28 } {
        let b = Block::read(&mut feed).unwrap();
        if let Some(at) = previous {
            assert_eq!(b.sample, at + 1920);
        }
        previous = Some(b.sample);
        if b.sample + 1920 > start {
            assert!(b.pcm.iter().all(|v| *v == 0));
            silence += 1;
        }
    }
    assert!(
        silence >= 18,
        "only {silence} silent blocks, standby at {start}, observed after {hide_ms} ms, last sample {previous:?}"
    );
    drop(feed);
    window.change(if size_lock { 4 } else { 3 });
    let resumed = wait(&addr, |s| {
        s["standby"]["blocked_by"].is_null() && s["scene"]["capture_issues"]["2"].is_null()
    });
    assert_eq!(resumed["standby"]["active"], true);
    assert_eq!(resumed["scene"]["capture_health"][0]["available"], true);
    assert!(
        resumed["scene"]["capture_health"][0]["recoveries"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(resumed["standby"]["trigger"], loss);
    scene.id = 7;
    scene.background = [30, 185, 50];
    scene.layers.pop();
    assert_eq!(
        admin(
            &addr,
            json!({"command":"take_scene","session_id":ID,"scene":scene,"expected":0})
        )["accepted"],
        1
    );
    wait(&addr, |s| {
        s["scene"]["version"] == 1
            && s["recording"]["duration_ms"].as_u64().unwrap_or_default() * 48 > start + 80000
    });
    assert_eq!(admin(&addr, restore)["error"], "standby scene changed");
    let off = switch(&addr, 1, false, Some(1));
    assert!(off["standby"]["trigger"].is_null());
    let end = off["standby"]["sample_48k"].as_u64().unwrap();
    wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() * 48 > end + 60000
    });
    let file = finish(&mut process, &addr, root, &spec);
    let out = evidence(if size_lock {
        "size-lock"
    } else if custom {
        "loop"
    } else {
        "window"
    });
    let mut result = json!({"on":on["standby"],"after_window_returns":resumed["standby"],"off":off["standby"],"hide_to_observation_ms":hide_ms,"silent_monitor_blocks":silence});
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let path = root.join(format!("net{i}.flv"));
        let name = ["landscape", "portrait"][i];
        result[name] = check(&path, end - start);
        if let Some(out) = &out {
            std::fs::copy(path, out.join(format!("{name}.flv"))).unwrap();
        }
    }
    result["recording"] = check(&file, end - start);
    if size_lock {
        for (path, key) in [(&file, "recording"), (&root.join("net1.flv"), "portrait")] {
            let raw = decode(
                path,
                &[
                    "-an",
                    "-vf",
                    "scale=16:16:flags=area",
                    "-pix_fmt",
                    "rgb24",
                    "-f",
                    "rawvideo",
                ],
            );
            let frames = raw.as_chunks::<768>().0;
            let first = result[key]["start_frame"].as_u64().unwrap() as usize;
            assert!(
                frames[..first]
                    .iter()
                    .all(|p| p[408..411].iter().all(|v| *v < 40))
            );
        }
        result["size_guard"] = json!({"expected":reviewed,"resized":resized,"problem":on["scene"]["capture_health"][0]["problem"]});
        eprintln!(
            "Size guard evidence {}",
            json!({"expected":reviewed,"resized":resized,"mismatch_rejected":true,
            "manual_return_required":true,"mask_checked":true,"delay_ms":200,"silent_monitor_blocks":silence,
            "landscape":result["landscape"],"portrait":result["portrait"],"recording":result["recording"],
            "cover_sample":start,"return_sample":end,"observation_ms":hide_ms})
        );
    }
    let mut diag = vec![];
    orange_sessions::export(&data, 1, ID, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    let events = quality_events(&diag);
    assert!(events.iter().any(|e| e["change"] == "interrupted"));
    assert!(events.iter().any(|e| e["change"] == "recovered"));
    assert_eq!(events.last().unwrap()["change"], "end");
    assert!(events.iter().all(|e| e["reading"]["scene"] == 6));
    result["capture_health"] = json!(events);
    assert!(diag.contains("来源中断备用 · 场景 #6 · 窗口 #2"));
    assert_eq!(diag.contains("自定义静音场景"), custom);
    assert!(
        !diag.contains("私有备用标题")
            && !diag.contains(CLASS)
            && !diag.contains("不导出的场景名称")
            && !diag.contains("127.0.0.1")
    );
    eprintln!("{result}");
    if let Some(out) = out {
        std::fs::write(out.join("diagnostics.jsonl"), diag).unwrap();
        std::fs::copy(file, out.join("portrait.mp4")).unwrap();
        std::fs::write(
            out.join("result.json"),
            serde_json::to_vec_pretty(&result).unwrap(),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "dedicated non-activating colour window, Windows Graphics Capture, local recording"]
fn closing_outgoing_window_during_dissolve_blocks_restoration_until_cut_finishes() {
    use super::profiles::{ID, config, finish, wait, worker};
    use orange_program::{
        scene::Scene,
        video::{Profile, Resolution},
    };
    let window = TestWindow::open();
    let dir = tempfile::tempdir().unwrap();
    let mut scene = Scene::new(4, "演示".into());
    scene
        .add(Input::Capture {
            source: Kind::Window,
            standby_on_loss: true,
            stretch: true,
            target: Some(window.target()),
        })
        .unwrap();
    let spec = Profile {
        resolution: Resolution::P540,
        ..Default::default()
    };
    let mut cfg = config(dir.path(), &spec);
    cfg["scene"] = json!(scene);
    cfg["captures"] = json!(scene.bindings());
    let (mut process, addr) = start_executable(&worker(), dir.path(), json!([]), cfg);
    wait(&addr, |s| {
        s["scene"]["version"] == 0
            && s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 500
    });
    let mut next = Scene::new(5, "后续节目".into());
    next.background = [30, 185, 50];
    assert_eq!(
        admin(
            &addr,
            json!({"command":"take_scene","scene":next,"session_id":ID,"expected":0,"transition":{"effect":"dissolve","duration_ms":2000}})
        )["accepted"],
        1
    );
    let cut = wait(&addr, |s| {
        s["scene"]["transition"]["elapsed_ms"]
            .as_u64()
            .unwrap_or_default()
            >= 200
    });
    let at = cut["scene"]["transition"]["start_sample_48k"]
        .as_u64()
        .unwrap();
    drop(window);
    let held = wait(&addr, |s| {
        s["standby"]["active"] == true && s["standby"]["pending"] == false
    });
    assert_eq!(held["standby"]["blocked_by"]["scene"], 4);
    assert_eq!(held["scene"]["pending"], true);
    let start = held["standby"]["sample_48k"].as_u64().unwrap();
    assert!(start > at && start < at + 96000);
    let after = wait(&addr, |s| {
        s["scene"]["version"] == 1 && s["standby"]["blocked_by"].is_null()
    });
    assert_eq!(after["standby"]["active"], true);
    let live = super::standby::switch(&addr, 1, false, Some(1));
    let end = live["standby"]["sample_48k"].as_u64().unwrap();
    wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() * 48 > end + 24000
    });
    let file = finish(&mut process, &addr, dir.path(), &spec);
    let raw = decode(
        &file,
        &[
            "-an",
            "-vf",
            "scale=128:128:flags=area",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let pics = raw.as_chunks::<49152>().0;
    let first = (start / 1920) as usize;
    let last = (end / 1920) as usize;
    assert!(pics[first - 1][0] > 100 && pics[last][1] > 140);
    for pic in &pics[first..last] {
        assert!(pic[0] < 40 && pic[1] < 50 && pic[2] < 65);
        assert!(
            pic.as_chunks::<3>()
                .0
                .iter()
                .any(|p| p[0] > 180 && p[1] > 100 && p[2] < 110)
        );
    }
    if let Some(out) = super::standby::evidence("dissolve") {
        std::fs::copy(file, out.join("cut.flv")).unwrap();
        std::fs::write(out.join("result.json"),serde_json::to_vec_pretty(&json!({"transition_start":at,"enter":held["standby"],"after":after["standby"],"return":live["standby"],"slate_frames":last-first})).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "dedicated test window, independent preview and media processes, FFmpeg"]
fn shared_preview_and_live_keep_one_source_through_detach_and_take() {
    use super::profiles::{ID, config, finish, wait, worker};
    use orange_capture::{Inputs, Scope};
    use orange_program::{
        canvas::Canvas,
        scene::{Compositor, Pictures, Scene},
        video::{Profile, Resolution},
    };
    let window = TestWindow::open();
    let profile = Profile {
        resolution: Resolution::P540,
        ..Default::default()
    };
    let directory = tempfile::tempdir().unwrap();
    let dir = directory.path();
    let mut scene = Scene::new(1, "全屏".into());
    scene
        .add(Input::Capture {
            source: Kind::Window,
            target: Some(window.target()),
            stretch: true,
            standby_on_loss: false,
        })
        .unwrap();
    let scope = Scope::new(CONTROL_KEY, worker());
    let preview = |s: &Scene| {
        let mut input = Inputs::default();
        input.sync_in(s.bindings(), Some(&scope));
        input.wait_ready(Duration::from_secs(5)).unwrap();
        input
    };
    let draft = red_preview(&scene, 1);
    let marker = draft.sample().instances[&1];
    let mut cfg = config(dir, &profile);
    cfg["scene"] = json!(scene);
    cfg["captures"] = json!(scene.bindings());
    cfg["recording"]["container"] = "mp4".into();
    let (mut process, addr) = start_executable(&worker(), dir, json!([]), cfg);
    let active = wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 500
    });
    assert_eq!(active["scene"]["capture_instances"]["1"], marker);
    assert!(!active.to_string().contains(CLASS));
    let mut next = Scene::new(2, "画中画".into());
    next.add(Input::Solid { rgb: [20, 60, 210] }).unwrap();
    next.add(scene.layers[0].input.clone()).unwrap();
    next.layers[1].landscape.bounds = Rect {
        x: 500,
        y: 500,
        w: 500,
        h: 500,
    };
    next.layers[1].landscape.crop = Rect {
        x: 0,
        y: 50,
        w: 900,
        h: 900,
    };
    let inset = preview(&next);
    assert_eq!(inset.sample().instances[&2], marker);
    let mut compositor =
        Compositor::with_pictures(&next, Canvas::Landscape, true, &Pictures::default()).unwrap();
    let mut pixels = vec![0; 320 * 180 * 4];
    compositor.render_frames(0, &mut pixels, &inset.sample().frames);
    assert!(pixels[2] > 180 && pixels[(150 * 320 + 280) * 4] > 180);
    // Stop both preview subscriptions for longer than the helper's idle grace.
    drop(draft);
    drop(inset);
    std::thread::sleep(Duration::from_millis(600));
    let detached = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(detached["scene"]["capture_instances"]["1"], marker);
    assert!(
        detached["scene"]["capture_issues"]
            .as_object()
            .unwrap()
            .is_empty()
    );
    let reattached = preview(&next);
    assert_eq!(reattached.sample().instances[&2], marker);
    assert_eq!(
        admin(
            &addr,
            json!({"command":"take_scene","scene":next,"captures":next.bindings(),"session_id":ID,"expected":0})
        )["accepted"],
        1
    );
    let taken = wait(&addr, |s| s["scene"]["version"] == 1);
    let at = taken["scene"]["sample_48k"].as_u64().unwrap();
    assert_eq!(taken["scene"]["capture_instances"]["2"], marker);
    wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() * 48 > at + 42000
    });
    let path = finish(&mut process, &addr, dir, &profile);
    std::thread::sleep(Duration::from_millis(550));
    let last = reattached.sample();
    assert_eq!(last.instances[&2], marker);
    assert!(last.frames[&2].get_pixel(15, 15)[0] > 175);
    drop(reattached);
    let raw = decode(
        &path,
        &[
            "-an",
            "-vf",
            "scale=32:32:flags=area",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let pics = raw.as_chunks::<3072>().0;
    let index = (at / 1920) as usize;
    assert!(index > 20 && pics.len() > index + 15);
    for (i, p) in pics[..index].iter().enumerate() {
        assert!(
            p[0] > 170 && p[2] < 70,
            "unexpected full frame {i} of {index}, corner {:?}, centre {:?}",
            &p[..3],
            &p[1584..1587]
        );
    }
    assert!(
        pics[index..]
            .iter()
            .all(|p| p[2] > 170 && p[0] < 80 && p[(27 * 32 + 27) * 3] > 170)
    );
    let mut diag = vec![];
    orange_sessions::export(&dir.join("Orange Streaming"), 1, ID, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    for private in [
        CONTROL_KEY,
        CLASS,
        &marker.to_string(),
        "capture_instances",
        "OrangeStreaming-Capture",
    ] {
        assert!(!diag.contains(private));
    }
    let proof = json!({"same_instance_before_and_after_take":true,"preview_detach_ms":600,"preview_alive_after_worker_ms":550,"full_frames":index,"inset_frames":pics.len()-index,"sample_48k":at,"capture_issues_on_detach":detached["scene"]["capture_issues"]});
    eprintln!("{proof}");
    if let Some(out) = super::standby::evidence("shared-window") {
        std::fs::copy(path, out.join("shared.mp4")).unwrap();
        std::fs::write(out.join("diagnostics.jsonl"), diag).unwrap();
        std::fs::write(
            out.join("result.json"),
            serde_json::to_vec_pretty(&proof).unwrap(),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "one dedicated colour window and a local recording with independent FFmpeg decoding"]
fn window_key_is_preview_only_until_the_take_and_does_not_hide_a_lost_capture() {
    use super::profiles::{ID, config, finish, wait, worker};
    use orange_program::{
        canvas::Canvas,
        scene::{
            Compositor, Scene,
            effects::{Effects, Key},
        },
        video::Profile,
    };
    let window = TestWindow::open();
    let tmp = tempfile::tempdir().unwrap();
    let spec = Profile::default();
    let mut s = Scene::new(1, "窗口抠像".into());
    s.background = [26, 56, 178];
    s.add(Input::Solid { rgb: [230, 65, 32] }).unwrap();
    s.layers[0].landscape.bounds.h = 100;
    s.add(Input::Capture {
        source: Kind::Window,
        standby_on_loss: false,
        stretch: true,
        target: Some(window.target()),
    })
    .unwrap();
    s.layers[1].landscape.bounds = Rect {
        x: 100,
        y: 100,
        w: 800,
        h: 800,
    };
    let mut cfg = config(tmp.path(), &spec);
    cfg["scene"] = json!(s);
    cfg["captures"] = json!(s.bindings());
    let (mut process, addr) = start_executable(&worker(), tmp.path(), json!([]), cfg);
    wait_colour(&addr, [220, 32, 32], false);
    window.change(1);
    let green = wait_colour(&addr, [40, 220, 40], false);
    let scope = orange_capture::Scope::new(CONTROL_KEY, worker());
    let mut feed = orange_capture::Inputs::default();
    feed.sync_in(s.bindings(), Some(&scope));
    feed.wait_ready(Duration::from_secs(5)).unwrap();
    let snapshot = feed.sample();
    let current = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(
        current["scene"]["capture_instances"]["2"],
        snapshot.instances[&2]
    );
    s.layers[1].landscape.effects = Effects {
        key: Some(Key::default()),
        radius: 15,
        border: 25,
        brightness: 30,
        ..Default::default()
    };
    let mut preview = Compositor::prepare(&s, Canvas::Landscape, true).unwrap();
    let mut pixels = vec![0; 320 * 180 * 4];
    preview.render_frames(0, &mut pixels, &snapshot.frames);
    assert_eq!(
        pixels.as_chunks::<4>().0[90 * 320 + 160],
        [26, 56, 178, 255]
    );
    std::thread::sleep(Duration::from_millis(450));
    assert!(wait_colour(&addr, [40, 220, 40], false) >= green);
    assert_eq!(
        admin(
            &addr,
            json!({"session_id":ID,"command":"take_scene","scene":s,"captures":s.bindings(),"expected":0})
        )["accepted"],
        1
    );
    let cut = wait(&addr, |snap| snap["scene"]["version"] == 1);
    let at = cut["scene"]["sample_48k"].as_u64().unwrap();
    let keyed = wait_colour(&addr, [26, 56, 178], false);
    assert!(keyed >= at);
    std::thread::sleep(Duration::from_millis(500));
    drop(window);
    let lost = wait_colour(&addr, [45, 52, 63], true);
    std::thread::sleep(Duration::from_millis(400));
    let file = finish(&mut process, &addr, tmp.path(), &spec);
    let raw = decode(
        &file,
        &[
            "-an",
            "-vf",
            "scale=128:72:flags=area",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let frames = raw.as_chunks::<27648>().0;
    // The 14 px stroke starts at y=72. A 10:1 area resize mixes it
    // with the backing colour on both rows. Check its native interior.
    let full = decode(
        &file,
        &[
            "-an",
            "-vf",
            "crop=8:8:636:74",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let strokes = full.as_chunks::<192>().0;
    assert_eq!(strokes.len(), frames.len());
    let pixel =
        |n: u64, x: usize, y: usize| frames[(n / 1920) as usize].as_chunks::<3>().0[y * 128 + x];
    for n in (green..at).step_by(1920) {
        let c = pixel(n, 64, 36);
        assert!(c[1] > 180 && c[2] < 85, "{n} {c:?}");
    }
    for n in (at..=keyed + 15360).step_by(1920) {
        let c = pixel(n, 64, 36);
        assert!(c[0] < 60 && c[2] > 150, "{n} {c:?}");
        let line = &strokes[(n / 1920) as usize];
        assert!(
            line.iter().all(|v| *v > 220),
            "missing white border {line:?}"
        );
    }
    let neutral = pixel(lost, 64, 36);
    assert!(strokes[(lost / 1920) as usize].iter().all(|v| *v < 100));
    assert!(
        neutral
            .iter()
            .zip([45, 52, 63])
            .all(|(a, b)| a.abs_diff(b) < 15)
    );
    if let Some(out) = super::standby::evidence("window-key") {
        std::fs::copy(file, out.join("window.flv")).unwrap();
        std::fs::write(out.join("result.json"),serde_json::to_vec_pretty(&json!({"first_green":green,"take":at,"first_keyed_preview":keyed,"after_close":lost,"neutral":neutral,"video_frames":frames.len()})).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "dedicated test window and two independent local capture layers"]
fn capture_delay_is_per_layer_and_never_hides_signal_loss_or_replays_after_standby() {
    use super::{
        calibration::evidence,
        profiles::{config, finish, wait, worker},
        standby::switch,
    };
    use orange_program::{
        scene::Scene,
        video::{Profile, Rate, Resolution},
    };
    let proof = evidence("window");
    for rate in [Rate::Fps25, Rate::Fps30] {
        let window = TestWindow::open();
        let tmp = tempfile::tempdir().unwrap();
        let profile = Profile {
            resolution: Resolution::P540,
            rate,
            ..Default::default()
        };
        let mut scene = Scene::new(1, "同步窗口".into());
        for i in 0..2 {
            scene
                .add(Input::Capture {
                    source: Kind::Window,
                    stretch: true,
                    target: Some(window.target()),
                    standby_on_loss: false,
                })
                .unwrap();
            scene.layers[i].landscape.bounds = Rect {
                x: i as u16 * 500,
                y: 0,
                w: 500,
                h: 1000,
            };
        }
        scene.layers[1].video_delay_ms = 400;
        let draft = red_preview(&scene, 1);
        let mut cfg = config(tmp.path(), &profile);
        cfg["scene"] = json!(scene);
        cfg["captures"] = json!(scene.bindings());
        cfg["recording"]["container"] = "mp4".into();
        let (mut process, addr) = start_executable(&worker(), tmp.path(), json!([]), cfg);
        let live = wait(&addr, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 650
                && s["scene"]["capture_delays"]["2"]["warming"] == false
        });
        assert_eq!(
            live["scene"]["capture_instances"]["1"],
            draft.sample().instances[&1]
        );
        drop(draft);
        assert!(live["scene"]["capture_instances"]["1"].is_number());
        assert_eq!(
            live["scene"]["capture_instances"]["1"],
            live["scene"]["capture_instances"]["2"]
        );
        let readings = live["scene"]["capture_health"].as_array().unwrap();
        assert_eq!(readings.len(), 2);
        assert_eq!(readings[0]["layer"], 1);
        assert_eq!(readings[1]["layer"], 2);
        for field in [
            "polls",
            "updates",
            "available_polls",
            "content",
            "width",
            "height",
            "available",
            "resizes",
        ] {
            assert_eq!(
                readings[0][field], readings[1][field],
                "delayed picture changed raw capture statistics"
            );
        }
        let status = &live["scene"]["capture_delays"]["2"];
        assert_eq!(status["held_samples"], 19200);
        assert_eq!(status["limited"], false);
        window.change(5);
        std::thread::sleep(Duration::from_millis(950));
        let on = switch(&addr, 0, true, None);
        assert_eq!(on["scene"]["capture_delays"], json!({}));
        window.change(6);
        std::thread::sleep(Duration::from_millis(650));
        let off = switch(&addr, 1, false, Some(0));
        std::thread::sleep(Duration::from_millis(700));
        drop(window);
        let lost = wait(&addr, |s| {
            s["scene"]["capture_issues"]["2"].is_string()
                && s["scene"]["capture_delays"]["2"].is_null()
        });
        assert!(lost["scene"]["capture_issues"]["1"].is_string());
        for reading in lost["scene"]["capture_health"].as_array().unwrap() {
            assert_eq!(reading["available"], false);
            assert!(reading["problem"].is_string());
            assert!(reading["interruptions"].as_u64().unwrap() >= 1);
        }
        std::thread::sleep(Duration::from_millis(500));
        let file = finish(&mut process, &addr, tmp.path(), &profile);
        let picture = decode(
            &file,
            &[
                "-an",
                "-vf",
                "scale=16:16:flags=area",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
            ],
        );
        let frames = picture.as_chunks::<768>().0;
        let at = |s: &Value| {
            (s["standby"]["sample_48k"].as_u64().unwrap() / rate.samples() as u64) as usize
        };
        let (on, off) = (at(&on), at(&off));
        let mut tracks = vec![];
        for x in [4, 12] {
            let pixels: Vec<[u8; 3]> = frames
                .iter()
                .map(|f| f.as_chunks::<3>().0[128 + x])
                .collect();
            let green = pixels.iter().position(|p| p[1] > 165).unwrap();
            for (i, p) in pixels[..green].iter().enumerate() {
                assert!(
                    p[0] > 155 && p[1] < 100,
                    "expected red before frame {green}, frame {i} column {x} was {p:?}"
                );
            }
            assert!(pixels[green..on].iter().all(|p| p[1] > 165));
            assert!(pixels[on..off].iter().all(|p| p[1] < 80 && p[0] < 90));
            let missing = off + pixels[off..].iter().position(|p| p[0] < 80).unwrap();
            assert!(missing >= off + 8);
            assert!(
                pixels[off..missing]
                    .iter()
                    .all(|p| p[0] > 155 && p[1] < 100)
            );
            assert!(
                pixels[missing..]
                    .iter()
                    .all(|p| p[0].abs_diff(45) < 12 && p[1].abs_diff(52) < 12)
            );
            tracks.push((green, missing));
        }
        let gap = tracks[1].0 - tracks[0].0;
        assert_eq!(gap * rate.samples(), 19200);
        assert_eq!(tracks[0].1, tracks[1].1);
        let result = json!({"fps":rate.fps(),"frames":frames.len(),"enter":on,"return":off,"normal_and_delayed":tracks,"delta_frames":gap,"delay_status":status});
        eprintln!("{result}");
        if let Some(out) = &proof {
            std::fs::copy(file, out.join(format!("{}.mp4", rate.fps()))).unwrap();
            std::fs::write(
                out.join(format!("{}.json", rate.fps())),
                serde_json::to_vec_pretty(&result).unwrap(),
            )
            .unwrap();
        }
    }
}

#[test]
#[ignore = "dedicated non-activating test window, Windows Graphics Capture and FFmpeg"]
fn planned_take_rechecks_the_window_and_never_uses_a_stale_picture() {
    use super::profiles::{ID, wait, worker};
    use orange_program::scene::Scene;
    let window = TestWindow::open();
    let home = tempfile::tempdir().unwrap();
    let mut start = Scene::new(1, "实况".into());
    start.background = [15, 35, 215];
    let mut next = Scene::new(2, "private-target".into());
    next.add(Input::Capture {
        source: Kind::Window,
        target: Some(window.target()),
        stretch: true,
        standby_on_loss: false,
    })
    .unwrap();
    let cfg = json!({"session":{"id":ID,"room_id":1,"revision":1,"title":"定时画面","actor_key":"scene"},
        "recording":{"directory":home.path(),"canvas":"landscape","container":"mp4","segment_seconds":60},
        "scene":start,"captures":{}});
    let (mut proc, addr) =
        super::pattern::start_local(&worker(), home.path(), json!([]), cfg, true);
    wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 720
    });
    let arm = |slot: String, prior: u64| {
        let request = json!({"command":"preload_scene","slot":slot,"expected":0,"gate":0,
            "session_id":ID,"scene":next,"captures":next.bindings()});
        assert_eq!(admin(&addr, request)["preloaded"], slot);
        let cmd = json!({"command":"arm_scene","session_id":ID,"slot":slot,"plan":{"expected":0,"gate":0,"prior":prior,
            "transition":{"effect":"cut","duration_ms":0},"trigger":{"kind":"after","seconds":2}},
            "scene":next,"captures":next.bindings()});
        let mut stale = cmd.clone();
        stale["session_id"] = json!("0".repeat(32));
        assert_eq!(admin(&addr, stale)["error"], "stale session");
        let ack = admin(&addr, cmd);
        assert_eq!(ack["armed"], prior + 1, "{ack}");
        let view = wait(&addr, |s| {
            s["scene"]["automatic"]["event"]["phase"] == "armed"
        });
        assert_eq!(view["scene"]["automatic"]["captures"], 1);
        assert!(
            view["scene"]["capture_sources"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(!view.to_string().contains(CLASS));
    };
    arm("b".repeat(32), 0);
    window.change(2);
    let missing = wait(&addr, |s| {
        s["scene"]["automatic"]["event"]["phase"] == "failed"
    });
    assert_eq!(missing["scene"]["take_failed"], true);
    assert_eq!(missing["scene"]["version"], 0);
    window.change(3);
    std::thread::sleep(Duration::from_millis(320));
    arm("c".repeat(32), 1);
    window.change(5);
    let on = wait(&addr, |s| {
        s["scene"]["automatic"]["event"]["phase"] == "applied"
    });
    let cut = on["scene"]["sample_48k"].as_u64().unwrap();
    assert_eq!(on["scene"]["version"], 1);
    assert_eq!(
        on["scene"]["automatic"]["event"]["armed_48k"]
            .as_u64()
            .unwrap()
            + 96000,
        cut
    );
    assert_eq!(
        on["scene"]["capture_sources"],
        json!([{"kind":"window","layer":1}])
    );
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut proc);
    let root = home.path().join("Orange Streaming/SceneStudio");
    let log = orange_sessions::record(&root, 1, ID).unwrap();
    assert_eq!(log.recordings.len(), 1);
    assert!(log.recordings[0].complete);
    let mut bytes = vec![];
    orange_sessions::export(&root, 1, ID, &mut bytes).unwrap();
    let exported = String::from_utf8(bytes).unwrap();
    for marker in [CLASS, "private-target", "test-only", CONTROL_KEY] {
        assert!(!exported.contains(marker));
    }
    let out = tool("ffmpeg")
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(&log.recordings[0].path)
        .args([
            "-an",
            "-vf",
            "scale=32:32:flags=area",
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
    assert!(out.status.success());
    let (frames, extra) = out.stdout.as_chunks::<3072>();
    assert!(extra.is_empty() && frames.len() as u64 > cut / 1920 + 15);
    for (i, frame) in frames.iter().enumerate() {
        let p = 3 * (16 * 32 + 16);
        let rgb = &frame[p..p + 3];
        let correct = if 1920 * (i as u64) < cut {
            rgb[2] > 155 && rgb[0] < 70 && rgb[1] < 90
        } else {
            rgb[1] > 155 && rgb[0] < 95 && rgb[2] < 95
        };
        assert!(correct, "unexpected colour {i}: {rgb:?}");
    }
    println!(
        "Scheduled window {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"os":"windows",
        "frames":frames.len(),"first_failed_at":missing["scene"]["automatic"]["event"]["sample_48k"],
        "green_frame":cut/1920,"original_preserved":true,"stale_session_rejected":true,"stale_picture_frames":0})
    );
}

#[test]
#[ignore = "Windows Graphics Capture with a dedicated non-activating colour window and FFmpeg"]
fn playlist_stops_on_window_loss_and_requires_a_fresh_run() {
    use super::profiles::{ID, wait, worker};
    use orange_program::scene::Scene;
    let surface = TestWindow::open();
    let tmp = tempfile::tempdir().unwrap();
    let mut scene = Scene::new(1, "实况".into());
    scene.background = [15, 35, 215];
    let mut target = Scene::new(3, "private-playlist-window".into());
    target
        .add(Input::Capture {
            source: Kind::Window,
            target: Some(surface.target()),
            stretch: true,
            standby_on_loss: true,
        })
        .unwrap();
    let cfg = json!({"session":{"id":ID,"room_id":1,"revision":1,"title":"测试轮播","actor_key":"scene"},
        "scene":scene,"captures":{},"recording":{"directory":tmp.path(),"canvas":"landscape",
        "container":"mp4","segment_seconds":60}});
    let (mut process, addr) =
        super::pattern::start_local(&worker(), tmp.path(), json!([]), cfg, true);
    wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 700
    });
    scene.id = 2;
    let step = |s: &Scene| {
        json!({"scene":s,"captures":s.bindings(),"hold":{"kind":"seconds","seconds":3},
        "transition":{"effect":"cut","duration_ms":0}})
    };
    let request = |version: u64, prior: u64| {
        json!({"command":"start_playlist","session_id":ID,
        "playlist":{"expected":version,"prior":prior,"automatic":0,"gate":0,"rounds":1,"items":[step(&scene),step(&target)]}})
    };
    let mut unbound = request(0, 0);
    unbound["playlist"]["items"][1]["captures"] = json!({});
    assert!(admin(&addr, unbound)["error"].is_string());
    let mut stale = request(0, 0);
    stale["session_id"] = json!("0".repeat(32));
    assert_eq!(admin(&addr, stale)["error"], "stale session");
    let ready = |version: u64| {
        let snap = wait(&addr, |s| {
            s["scene"]["version"] == version && s["scene"]["playlist"]["ready"] == true
        });
        assert_eq!(snap["scene"]["playlist"]["captures"], 1);
        assert!(
            snap["scene"]["capture_sources"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(!snap.to_string().contains(CLASS));
    };
    assert_eq!(admin(&addr, request(0, 0))["playlist_run"], 1);
    ready(1);
    surface.change(2);
    let failed = wait(&addr, |s| {
        s["scene"]["playlist"]["event"]["phase"] == "failed"
    });
    assert_eq!(failed["scene"]["playlist"]["active"], false);
    assert_eq!(failed["scene"]["id"], 2);
    assert_eq!(failed["scene"]["version"], 1);
    assert_eq!(failed["scene"]["take_failed"], true);
    assert_eq!(failed["standby"]["active"], false);
    surface.change(3);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        admin(&addr, json!({"command":"snapshot"}))["scene"]["version"],
        1
    );
    let rev = failed["scene"]["playlist"]["event"]["revision"]
        .as_u64()
        .unwrap();
    let next = admin(&addr, request(1, rev));
    assert_eq!(next["playlist_run"], rev + 1);
    ready(2);
    surface.change(5);
    let green = wait(&addr, |s| {
        s["scene"]["playlist"]["event"]["phase"] == "complete"
    });
    let cut = green["scene"]["sample_48k"].as_u64().unwrap();
    assert_eq!(green["scene"]["id"], 3);
    assert_eq!(green["scene"]["version"], 3);
    assert_eq!(green["scene"]["capture_sources"][0]["kind"], "window");
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(&mut process);
    let dir = tmp.path().join("Orange Streaming/SceneStudio");
    let record = orange_sessions::record(&dir, 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    let mut bytes = Vec::new();
    orange_sessions::export(&dir, 1, ID, &mut bytes).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    for s in [CLASS, "private-playlist-window", CONTROL_KEY, "127.0.0.1"] {
        assert!(!text.contains(s));
    }
    let events = text
        .lines()
        .filter_map(|l| {
            let row: Value = serde_json::from_str(l).unwrap();
            (row["kind"] == "playlist").then(|| row["playlist"].clone())
        })
        .collect::<Vec<_>>();
    assert_eq!(events.iter().filter(|e| e["phase"] == "failed").count(), 1);
    assert_eq!(
        events.iter().filter(|e| e["phase"] == "complete").count(),
        1
    );
    let out = tool("ffmpeg")
        .args(["-v", "error", "-nostdin", "-xerror", "-i"])
        .arg(&record.recordings[0].path)
        .args([
            "-an",
            "-vf",
            "scale=16:16:flags=area",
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
    assert!(out.status.success());
    let (frames, rest) = out.stdout.as_chunks::<768>();
    assert!(rest.is_empty() && frames.len() > cut as usize / 1920 + 15);
    for (i, pic) in frames.iter().enumerate() {
        let p = 3 * (8 * 16 + 8);
        let rgb = &pic[p..p + 3];
        let correct = if i * 1920 < cut as usize {
            rgb[2] > 155 && rgb[1] < 90 && rgb[0] < 70
        } else {
            rgb[1] > 155 && rgb[2] < 95 && rgb[0] < 95
        };
        assert!(correct, "unexpected frame {i}: {rgb:?}");
    }
    println!(
        "Playlist window {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"os":"windows","frames":frames.len(),
        "failed_at":failed["scene"]["playlist"]["event"]["sample_48k"],"green_frame":cut/1920,
        "stale_session_rejected":true,"unbound_rejected":true,"stale_frames":0,"kept_original":true,
        "new_run_required":true,"export_redacted":true})
    );
}

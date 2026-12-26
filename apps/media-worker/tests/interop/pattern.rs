use super::*;
use base64::Engine;
use orange_program::scene::{ImageStore, Input, Rect, Scene};

fn overlay(root: &Path, scene: &mut Scene) -> PathBuf {
    let profile = root.join(crate::WORKER_PROFILE);
    let store = ImageStore::new(&profile);
    let path = root.join("透明角标.png");
    // Keep the transparent area noisy so the test file exceeds the control channel limit.
    let mut n = 11u32;
    image::RgbaImage::from_fn(640, 360, |x, _| {
        n = n.wrapping_mul(1664525).wrapping_add(1013904223);
        let [r, g, b, _] = n.to_be_bytes();
        image::Rgba(match x {
            0..=199 => [244, 244, 244, 255],
            200..=419 => [244, 244, 244, 128],
            _ => [r, g, b, 0],
        })
    })
    .save(&path)
    .unwrap();
    assert!(path.metadata().unwrap().len() > 32768);
    let digest = store.import_file(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    scene
        .add(Input::Image {
            digest: digest.clone(),
            stretch: true,
        })
        .unwrap();
    let img = scene.layers.last_mut().unwrap();
    let rect = Rect {
        x: 100,
        y: 100,
        w: 800,
        h: 120,
    };
    img.landscape.bounds = rect;
    img.portrait.bounds = rect;
    scene
        .add(Input::Text {
            text: "橙子直播".into(),
            rgb: [245, 245, 245],
            size: 100,
        })
        .unwrap();
    let title = scene.layers.last_mut().unwrap();
    let rect = Rect {
        x: 100,
        y: 240,
        w: 800,
        h: 160,
    };
    title.landscape.bounds = rect;
    title.portrait.bounds = rect;
    profile.join("scene-images").join(digest)
}

#[test]
fn scene_control_carries_only_references_and_pins_pixels_across_corruption() {
    let dir = tempfile::tempdir().unwrap();
    let mut deck = orange_program::scene::Deck::default();
    let file = overlay(dir.path(), &mut deck.scenes[1]);
    let bytes = std::fs::read(&file).unwrap();
    let (mut worker, addr) = start_source(dir.path(), json!([]), json!({"scene":deck.scenes[0]}));
    let snapshot = |version: u64, after: Option<u64>| {
        let end = Instant::now() + Duration::from_secs(12);
        loop {
            let s = admin(
                &addr,
                json!({"command":"snapshot","preview":true,"canvas":"landscape"}),
            );
            if s["scene"]["version"] == version
                && s["preview"]["sample_48k"]
                    .as_u64()
                    .is_some_and(|v| after.is_none_or(|before| v > before))
            {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(s["preview"]["jpeg"].as_str().unwrap())
                    .unwrap();
                break (
                    s["preview"]["sample_48k"].as_u64().unwrap(),
                    image::load_from_memory(&bytes).unwrap().to_rgb8(),
                );
            }
            assert!(Instant::now() < end, "{s}");
            std::thread::sleep(Duration::from_millis(40));
        }
    };
    let (at, old) = snapshot(0, None);
    let mut take = json!({"command":"take_scene","expected":0,"scene":deck.scenes[1]});
    assert!(take.to_string().len() < 2048);
    std::fs::remove_file(&file).unwrap();
    assert!(admin(&addr, take.clone())["error"].is_string());
    let (_, still) = snapshot(0, Some(at));
    assert_eq!(old.get_pixel(16, 10), still.get_pixel(16, 10));
    std::fs::write(&file, &bytes).unwrap();
    assert_eq!(admin(&addr, take.clone())["accepted"], 1);
    let (at, frame) = snapshot(1, None);
    assert!(frame.get_pixel(50, 30)[0] > 210);
    assert!((100..160).contains(&frame.get_pixel(155, 30)[0]));
    assert!(frame.get_pixel(260, 30)[0] < 60);
    std::fs::write(&file, b"corrupt").unwrap();
    assert_eq!(admin(&addr, take.clone())["accepted"], 1);
    take["expected"] = json!(1);
    assert!(admin(&addr, take)["error"].is_string());
    let (_, still) = snapshot(1, Some(at));
    assert_eq!(frame.get_pixel(50, 30), still.get_pixel(50, 30));
    drop(worker.0.stdin.take());
    wait_exit(&mut worker);
}

fn start(dir: &Path, destinations: Value) -> (Process, String) {
    start_source(dir, destinations, json!({"test_pattern":{"tone":true}}))
}

pub(super) fn start_source(dir: &Path, destinations: Value, source: Value) -> (Process, String) {
    start_executable(
        Path::new(env!("CARGO_BIN_EXE_orange-media-worker")),
        dir,
        destinations,
        source,
    )
}

pub(super) fn start_executable(
    executable: &Path,
    dir: &Path,
    destinations: Value,
    source: Value,
) -> (Process, String) {
    start_local(executable, dir, destinations, source, false)
}

pub(super) fn start_local(
    executable: &Path,
    dir: &Path,
    destinations: Value,
    source: Value,
    independent: bool,
) -> (Process, String) {
    let mut command = Command::new(executable);
    if independent {
        command.arg("--studio-output");
    }
    let mut worker = Process(
        command
            .env("HOME", dir)
            .env("LOCALAPPDATA", dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut config = json!({
        "listen":"127.0.0.1:0","app":"live","stream_key":"unused",
        "control_token":CONTROL_KEY,
        "destinations":destinations
    });
    config
        .as_object_mut()
        .unwrap()
        .extend(source.as_object().unwrap().clone());
    writeln!(worker.0.stdin.as_mut().unwrap(), "{config}").unwrap();
    let output = worker.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Ok(event) = serde_json::from_str::<Value>(&line) {
                if let Some(addr) = event["control"].as_str() {
                    let _ = tx.send(addr.to_string());
                }
                if event["source"] == "failed" {
                    eprintln!("pattern error: {event}");
                }
            }
        }
    });
    (worker, rx.recv_timeout(Duration::from_secs(10)).unwrap())
}

#[test]
fn rejected_take_leaves_preview_running_and_valid_take_uses_one_revision() {
    let dir = tempfile::tempdir().unwrap();
    let deck = orange_program::scene::Deck::default();
    let (mut worker, addr) = start_source(dir.path(), json!([]), json!({"scene":deck.scenes[0]}));
    let until = Instant::now() + Duration::from_secs(10);
    let ready = |version: u64| loop {
        let s = admin(&addr, json!({"command":"snapshot","preview":true}));
        if s["scene"]["version"] == version && s["preview"]["jpeg"].is_string() {
            break s;
        }
        assert!(Instant::now() < until, "{s}");
        std::thread::sleep(Duration::from_millis(50));
    };
    let a = ready(0);
    let take = json!({"command":"take_scene","expected":0,"scene":deck.scenes[1]});
    let mut invalid = take.clone();
    invalid["scene"]["layers"][0]["portrait"]["bounds"]["w"] = json!(0);
    assert!(admin(&addr, invalid)["error"].is_string());
    assert_eq!(ready(0)["scene"], a["scene"]);
    assert_eq!(admin(&addr, take.clone())["accepted"], 1);
    assert_eq!(admin(&addr, take.clone())["accepted"], 1);
    let b = ready(1);
    assert_eq!(b["scene"]["name"], "画中画");
    assert!(
        b["preview"]["sample_48k"].as_u64().unwrap() >= b["scene"]["sample_48k"].as_u64().unwrap()
    );
    assert_eq!(admin(&addr, take)["accepted"], 1);
    assert_eq!(
        admin(
            &addr,
            json!({"command":"take_scene","expected":0,"scene":deck.scenes[0]})
        )["error"],
        "scene changed"
    );
    assert_eq!(ready(1)["scene"], b["scene"]);
    drop(worker.0.stdin.take());
    wait_exit(&mut worker);
}

#[test]
#[ignore = "requires FFmpeg and Windows Media Foundation"]
fn cut_switches_both_encoded_canvases_and_tone_on_same_clock() {
    let dir = tempfile::tempdir().unwrap();
    let ports: Vec<_> = (0..2)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let servers: Vec<_> = ports
        .iter()
        .map(|s| format!("rtmp://{}/live", s.local_addr().unwrap()))
        .collect();
    drop(ports);
    let mut sinks: Vec<_> = servers
        .iter()
        .enumerate()
        .map(|(i, server)| receiver(&format!("{server}/test"), dir.path(), &format!("out{i}")))
        .collect();
    let mut deck = orange_program::scene::Deck::default();
    deck.scenes[0].tone = true;
    let image_file = overlay(dir.path(), &mut deck.scenes[1]);
    let image_bytes = image_file.metadata().unwrap().len();
    let evidence = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").map(|root| {
        let dir = PathBuf::from(root).join(format!(
            "scene-cut-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    });
    let mut measurements = vec![];
    let session = "1234567890abcdef1234567890abcdef";
    let (mut worker, addr) = start_source(
        dir.path(),
        json!([
            {"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}
        ]),
        json!({"scene":deck.scenes[0],"session":{"id":session,"room_id":1,"revision":2,"title":"切换验证","actor_key":"scene"},
            "recording":{"directory":dir.path(),"canvas":"portrait","segment_seconds":60}}),
    );
    let until = Instant::now() + Duration::from_secs(60);
    let mut start = None;
    let mut taken = false;
    let state = loop {
        let s = admin(&addr, json!({"command":"snapshot"}));
        assert_ne!(s["source"], "failed", "{s}");
        let outputs = s["destinations"].as_array().unwrap();
        if outputs.len() == 2
            && outputs.iter().all(|o| o["state"] == "sending")
            && let Some(sample) = s["programme"]["sample_48k"].as_u64()
        {
            let first = *start.get_or_insert(sample);
            if !taken && sample >= first + 96000 {
                let mut request = json!({"command":"take_scene","expected":0,"scene":deck.scenes[1],"session_id":"stale"});
                assert_eq!(admin(&addr, request.clone())["error"], "stale session");
                request["session_id"] = json!(session);
                let saved = std::fs::read(&image_file).unwrap();
                std::fs::remove_file(&image_file).unwrap();
                assert!(admin(&addr, request.clone())["error"].is_string());
                assert_eq!(
                    admin(&addr, json!({"command":"snapshot"}))["scene"]["version"],
                    0
                );
                std::fs::write(&image_file, saved).unwrap();
                assert_eq!(admin(&addr, request.clone())["accepted"], 1);
                std::fs::remove_file(&image_file).unwrap();
                assert_eq!(admin(&addr, request)["accepted"], 1);
                taken = true;
            }
            if s["scene"]["version"] == 1
                && sample >= s["scene"]["sample_48k"].as_u64().unwrap() + 96000
            {
                break s;
            }
        }
        assert!(Instant::now() < until, "{s}");
        std::thread::sleep(Duration::from_millis(60));
    };
    let cut = state["scene"]["sample_48k"].as_u64().unwrap();
    assert!(cut.is_multiple_of(1920));
    assert_eq!(
        admin(&addr, json!({"command":"shutdown","session_id":session}))["stopping"],
        true
    );
    wait_exit(&mut worker);
    let journal =
        orange_sessions::record(&dir.path().join(crate::WORKER_PROFILE), 1, session).unwrap();
    assert_eq!(journal.mode, "scene");
    assert_eq!(journal.recordings.len(), 1);
    let recording = &journal.recordings[0];
    assert!(recording.complete && recording.canvas == "portrait");
    assert_eq!(state["programme"]["video_encoders"], 2);
    let local = packets(Path::new(&recording.path), "v");
    if let Some(root) = &evidence {
        std::fs::copy(&recording.path, root.join("local-portrait.flv")).unwrap();
    }
    let cuts: Vec<_> = journal
        .events
        .iter()
        .filter(|e| e.2 == "scene_take")
        .map(|e| e.3.clone())
        .collect();
    assert_eq!(cuts.len(), 2, "{cuts:?}");
    assert!(cuts.contains(&format!("#2 · v2 · {} ms", cut / 48)));
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let path = dir.path().join(format!("out{i}.flv"));
        let output = state["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["destination"] == ["wide", "tall"][i])
            .unwrap();
        let origin = output["source_origin_ms"].as_u64().unwrap();
        let switch_ms = cut / 48 - origin;
        let video = packets(&path, "v");
        if i == 1 {
            assert_eq!(origin % 40, 0);
            let offset = origin as usize / 40;
            for (n, packet) in video.iter().enumerate() {
                assert_eq!(packet["data_hash"], local[offset + n]["data_hash"]);
            }
            eprintln!(
                "{} portrait H.264 packets match local recording",
                video.len()
            );
        }
        assert!(
            video
                .windows(2)
                .all(|w| (seconds(&w[1]) - seconds(&w[0]) - 0.04).abs() < 0.001)
        );
        let frames = decode(
            &path,
            &[
                "-an",
                "-vf",
                "scale=16:16:flags=neighbor",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
            ],
        );
        let (decoded, partial) = frames.as_chunks::<256>();
        assert!(partial.is_empty());
        assert_eq!(decoded.len(), video.len());
        let first_inset = decoded
            .iter()
            .position(|frame| frame[0] < 80)
            .expect("cut to inset");
        let timestamp = (seconds(&video[first_inset]) * 1000.).round() as u64;
        assert_eq!(timestamp, switch_ms);
        assert!(decoded[..first_inset].iter().all(|f| f[0] > 180));
        assert!(decoded[first_inset..].iter().all(|f| f[0] < 80));
        let check = decode(
            &path,
            &[
                "-an",
                "-vf",
                "scale=160:90:flags=area",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
            ],
        );
        let frame = check.as_chunks::<14400>().0.last().unwrap();
        let row = &frame[14 * 160..15 * 160];
        assert!(row[25] > 200 && (105..165).contains(&row[75]) && row[130] < 65);
        let ink = frame[22 * 160..36 * 160]
            .iter()
            .filter(|&&x| x > 120)
            .count();
        assert!(ink > 25, "Chinese title missing from canvas {i}: {ink}");
        eprintln!(
            "canvas {i}: alpha bands {:?}, title pixels {ink}",
            [row[25], row[75], row[130]]
        );
        // The left edge of the inset starts at different positions in the two layouts.
        let pixel = decoded[first_inset + 1][11 * 16 + 7];
        if i == 0 {
            assert!(pixel < 80, "{pixel}");
        } else {
            assert!(pixel > 145, "{pixel}");
        }
        let audio = decode(&path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
        let pcm: Vec<_> = audio
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect();
        let at = (switch_ms * 48) as usize
            - (seconds(&packets(&path, "a")[0]) * 48000.).round() as usize;
        assert!(at > 48000 && pcm.len() > at + 48000);
        assert!(pcm[..at].iter().any(|v| v.unsigned_abs() > 1000));
        assert!(pcm[at + 4800..].iter().all(|v| v.unsigned_abs() < 500));
        eprintln!(
            "canvas {i}: {} frames, switch at source {} ms, tone stopped",
            video.len(),
            origin + timestamp
        );
        if let Some(dir) = &evidence {
            let canvas = ["landscape", "portrait"][i];
            let file = format!("{canvas}.flv");
            std::fs::copy(&path, dir.join(&file)).unwrap();
            let image = decode(
                &path,
                &[
                    "-an",
                    "-ss",
                    &format!("{:.3}", (timestamp + 240) as f64 / 1000.),
                    "-frames:v",
                    "1",
                    "-c:v",
                    "png",
                    "-f",
                    "image2pipe",
                ],
            );
            let preview = image::load_from_memory(&image).unwrap();
            let size = (preview.width(), preview.height());
            assert_eq!(size, [(1280, 720), (720, 1280)][i]);
            std::fs::write(dir.join(format!("{canvas}.png")), image).unwrap();
            measurements.push(
                json!({"file":file,"size":size,"frames":video.len(),"origin_ms":origin,
                "cut_relative_ms":timestamp,"cut_programme_ms":origin+timestamp,
                "luma_opaque_half_clear":[row[25],row[75],row[130]],"title_pixels":ink,
                "after_cut_peak_from_100ms":pcm[at+4800..].iter().map(|v|v.unsigned_abs()).max()}),
            );
        }
    }
    if let Some(dir) = evidence {
        let report = json!({"input_file_bytes":image_bytes,"scene_json_bytes":serde_json::to_vec(&deck.scenes[1]).unwrap().len(),
            "journal":cuts,"cut_sample":cut,"outputs":measurements});
        std::fs::write(
            dir.join("report.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
        eprintln!("Scene cut evidence: {}", dir.display());
    }
}

pub(super) fn wait_exit(process: &mut Process) {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = process.0.try_wait().unwrap() {
            assert!(status.success(), "{status}");
            return;
        }
        assert!(Instant::now() < until, "process did not stop");
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn preview_has_no_broadcast_or_actor_and_closes_with_its_owner() {
    let dir = tempfile::tempdir().unwrap();
    let (mut worker, addr) = start(dir.path(), json!([]));
    let until = Instant::now() + Duration::from_secs(10);
    for (canvas, w, h) in [("landscape", 320, 180), ("portrait", 180, 320)] {
        loop {
            let s = admin(
                &addr,
                json!({"command":"snapshot","preview":true,"canvas":canvas}),
            );
            assert_eq!(s["destinations"], json!([]));
            assert!(s["session_id"].is_null() && s["history"].is_null());
            if let Some(jpeg) = s["preview"]["jpeg"].as_str() {
                assert_eq!(s["mode"], "test_pattern");
                assert_eq!(s["source"], "previewing");
                assert_eq!(s["preview"]["canvas"], canvas);
                let data = base64::engine::general_purpose::STANDARD
                    .decode(jpeg)
                    .unwrap();
                let img = image::load_from_memory(&data).unwrap().to_rgb8();
                assert_eq!(img.dimensions(), (w, h));
                assert!(img.get_pixel(w / 16, h / 2)[0] > 180);
                assert!(img.get_pixel(w * 15 / 16, h / 2)[0] < 50);
                break;
            }
            assert!(Instant::now() < until, "{s}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    assert!(
        admin(
            &addr,
            json!({"command":"speak","request_id":"1","text":"test"})
        )["error"]
            .is_string()
    );
    drop(worker.0.stdin.take());
    wait_exit(&mut worker);
}

#[test]
#[ignore = "requires FFmpeg and Windows Media Foundation"]
fn dual_canvas_signal_survives_independent_receivers() {
    let dir = tempfile::tempdir().unwrap();
    let ports: Vec<_> = (0..2)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let servers: Vec<_> = ports
        .iter()
        .map(|s| format!("rtmp://{}/live", s.local_addr().unwrap()))
        .collect();
    drop(ports);
    let mut sinks: Vec<_> = servers
        .iter()
        .enumerate()
        .map(|(i, server)| receiver(&format!("{server}/test"), dir.path(), &format!("out{i}")))
        .collect();
    let (mut worker, addr) = start(
        dir.path(),
        json!([
            {"id":"wide","server":servers[0],"stream_key":"test","canvas":"landscape"},
            {"id":"tall","server":servers[1],"stream_key":"test","canvas":"portrait"}
        ]),
    );
    let until = Instant::now() + Duration::from_secs(45);
    let mut first = None;
    loop {
        let s = admin(&addr, json!({"command":"snapshot"}));
        assert_ne!(s["source"], "failed", "{s}");
        let outputs = s["destinations"].as_array().unwrap();
        if outputs.len() == 2
            && outputs.iter().all(|o| o["state"] == "sending")
            && let Some(frame) = s["programme"]["frame"].as_u64()
        {
            assert_eq!(s["programme"]["video_encoders"], 2);
            assert_eq!(s["programme"]["audio_encoders"], 1);
            assert!(s["programme"]["renderer_pid"].is_null());
            if frame >= *first.get_or_insert(frame) + 75 {
                break;
            }
        }
        assert!(Instant::now() < until, "{s}");
        std::thread::sleep(Duration::from_millis(150));
    }
    assert_eq!(
        admin(&addr, json!({"command":"shutdown"}))["stopping"],
        true
    );
    wait_exit(&mut worker);
    for (i, sink) in sinks.iter_mut().enumerate() {
        wait_exit(sink);
        let path = dir.path().join(format!("out{i}.flv"));
        let dims = tool("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height",
                "-of",
                "csv=p=0",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(dims.stdout).unwrap().trim(),
            ["1280,720", "720,1280"][i]
        );
        let video = packets(&path, "v");
        assert!(video.len() >= 65);
        assert!(
            video
                .windows(2)
                .all(|w| (seconds(&w[1]) - seconds(&w[0]) - 0.04).abs() < 0.001)
        );
        let frames = decode(
            &path,
            &[
                "-an",
                "-vf",
                "scale=16:16:flags=neighbor",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
            ],
        );
        let audio = decode(&path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
        let (samples, partial) = audio.as_chunks::<2>();
        assert!(partial.is_empty());
        let pcm: Vec<_> = samples.iter().copied().map(i16::from_le_bytes).collect();
        let audio_start = seconds(&packets(&path, "a")[0]);
        let mut deltas = Vec::new();
        let (decoded, partial) = frames.as_chunks::<256>();
        assert!(partial.is_empty());
        assert_eq!(decoded.len(), video.len());
        for (n, frame) in decoded.iter().enumerate() {
            if frame[248] < 180 {
                continue;
            }
            let pos = ((seconds(&video[n]) - audio_start) * 48000.).round() as usize;
            if pos < 4800 || pos + 9600 >= pcm.len() {
                continue;
            }
            let peak = |range: std::ops::Range<usize>| {
                pcm[range].iter().map(|v| v.unsigned_abs()).max().unwrap()
            };
            assert!(
                peak(pos + 6000..pos + 9600) < 500,
                "tone leaked outside pulse"
            );
            let onset = pcm[pos - 4800..pos + 4800]
                .iter()
                .position(|v| v.unsigned_abs() > 1000)
                .expect("missing pulse");
            deltas.push(onset.abs_diff(4800) as f64 / 48.);
        }
        eprintln!(
            "output {i}: {} frames, flash-to-tone differences {deltas:?} ms",
            video.len()
        );
        assert!(deltas.len() >= 2);
    }
}

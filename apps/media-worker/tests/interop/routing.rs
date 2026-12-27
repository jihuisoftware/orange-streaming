use super::{
    media::amplitude,
    pattern::{start_executable, wait_exit},
    *,
};
use orange_program::{
    mix::Levels,
    monitor_feed::{Block, VERSION},
    scene::{
        ImageStore, Input, Scene,
        media::{Clip, Sends},
    },
};

const ID: &str = "c0a0000000001234567890abcdef1234";
#[path = "boundary.rs"]
mod boundary;
#[path = "ducking.rs"]
mod ducking;
#[path = "instant.rs"]
mod instant;
#[path = "interrupt.rs"]
mod interrupt;
#[path = "taps.rs"]
mod taps;
const FREQ: [u32; 3] = [500, 1000, 1500];
fn exe() -> PathBuf {
    std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")))
}
fn proof() -> Option<PathBuf> {
    std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").map(|root| {
        let dir = PathBuf::from(root).join(format!(
            "routes-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        eprintln!("Routing evidence: {}", dir.display());
        dir
    })
}
fn setup(dir: &Path) -> (Scene, [u32; 3]) {
    let store = ImageStore::new(&dir.join(crate::WORKER_PROFILE));
    let mut scene = Scene::new(1, "独立音轨".into());
    let layers = FREQ.map(|hz| {
        let path = dir.join(format!("source-{hz}.wav"));
        assert!(
            tool("ffmpeg")
                .args([
                    "-nostdin",
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("sine=frequency={hz}:sample_rate=48000:duration=12")
                ])
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        let mut clip = Clip::new(store.import_clip(&path).unwrap());
        clip.repeat = true;
        scene.add(Input::Media { clip }).unwrap()
    });
    (scene, layers)
}
fn config(dir: &Path, scene: &Scene, levels: Levels) -> Value {
    json!({"scene":scene,"mix":{"levels":levels},"session":{"id":ID,"room_id":1,"revision":1,"title":"声音路由","actor_key":""},
        "recording":{"directory":dir,"canvas":"landscape","segment_seconds":60}})
}
fn wait(addr: &str, pred: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(22);
    loop {
        let s = admin(addr, json!({"command":"snapshot"}));
        assert_ne!(s["source"], "failed", "{s}");
        assert_ne!(s["recording"]["state"], "failed", "{s}");
        if pred(&s) {
            return s;
        }
        assert!(Instant::now() < end, "{s}");
        std::thread::sleep(Duration::from_millis(25));
    }
}
fn route(addr: &str, revision: u64, layer: u32, sends: Sends) {
    let cmd = json!({"session_id":ID,"command":"media_control","version":0,"revision":revision,
        "layer":layer,"transport":{"op":"route","sends":sends}});
    let ack = admin(addr, cmd.clone());
    assert_eq!(ack["media_revision"], revision + 1, "{ack}");
    assert_eq!(admin(addr, cmd)["error"], "media changed");
    wait(addr, |s| {
        s["scene"]["media_revision"] == revision + 1 && s["scene"]["media_pending"] == false
    });
}
fn adjust(addr: &str, revision: u64, levels: Levels) {
    let cmd = json!({"session_id":ID,"command":"set_levels","expected":revision,"levels":levels});
    assert_eq!(admin(addr, cmd)["version"], revision + 1);
    wait(addr, |s| s["mix"]["applied_version"] == revision + 1);
}
fn spectrum(pcm: &[i16], position: usize) -> [f64; 3] {
    FREQ.map(|hz| amplitude(pcm, position, f64::from(hz)))
}
fn verify(bands: [f64; 3], mask: u8) {
    for (i, value) in bands.into_iter().enumerate() {
        if mask & (1 << i) != 0 {
            assert!(
                (3700.0..4400.0).contains(&value),
                "missing source {i}: {bands:?}"
            );
        } else {
            assert!(value < 50., "leak from source {i}: {bands:?}");
        }
    }
}
struct Window {
    sample: u64,
    monitor: [f64; 3],
    masks: [u8; 3],
}
fn tap(addr: &str, masks: [u8; 3], dir: &Option<PathBuf>) -> Window {
    // A new subscription each time checks that the server applies the route
    // to the authenticated PCM feed, independent of a particular UI client.
    let (header, mut socket) = super::listening::subscribe(addr, CONTROL_KEY, ID);
    assert_eq!(header["monitor"], VERSION);
    let mut pcm = vec![];
    let mut start = 0;
    for i in 0..15 {
        let block = Block::read(&mut socket).unwrap();
        if i == 0 {
            start = block.sample;
        }
        assert_eq!(block.sample, start + i * 1920);
        pcm.extend_from_slice(&block.pcm);
    }
    let sample = start + 5 * 1920;
    if let Some(root) = dir {
        let bytes: Vec<_> = pcm.iter().flat_map(|p| p.to_le_bytes()).collect();
        std::fs::write(root.join(format!("monitor-{sample}.s16le")), bytes).unwrap();
    }
    let monitor = spectrum(&pcm, 9600);
    verify(monitor, masks[2]);
    Window {
        sample,
        monitor,
        masks,
    }
}
fn audio(path: &Path) -> Vec<i16> {
    let packets = packets(path, "a");
    for pair in packets.windows(2) {
        let dt = seconds(&pair[1]) - seconds(&pair[0]);
        assert!(
            (0.020..0.023).contains(&dt),
            "AAC clock gap: {dt}, {:?} -> {:?}",
            pair[0]["dts_time"],
            pair[1]["dts_time"]
        );
    }
    decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"])
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| i16::from_le_bytes(*p))
        .collect()
}
fn finish(worker: &mut Process, addr: &str, dir: &Path) -> PathBuf {
    assert_eq!(
        admin(addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
        true
    );
    wait_exit(worker);
    let history = orange_sessions::record(&dir.join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert!(history.recordings[0].complete);
    PathBuf::from(&history.recordings[0].path)
}

#[test]
#[ignore = "local FFmpeg receiver and Windows Media Foundation, no physical audio devices"]
fn live_sends_split_aac_keep_video_and_allow_monitor_reconnects() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let proof = proof();
    let (scene, layers) = setup(root);
    let target = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let url = format!("rtmp://{target}/live");
    let mut sink = receiver(&format!("{url}/check"), root, "network");
    let mut levels = Levels::default();
    let (mut worker, addr) = start_executable(
        &exe(),
        root,
        json!([
            {"id":"wide","server":url,"stream_key":"check","canvas":"landscape"}
        ]),
        config(root, &scene, levels),
    );
    let ready = wait(&addr, |s| {
        s["destinations"][0]["state"] == "sending"
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1400
    });
    assert_eq!(ready["programme"]["audio_encoders"], 1);
    let origin = ready["destinations"][0]["source_origin_ms"]
        .as_u64()
        .unwrap();
    let mut windows = vec![tap(&addr, [7, 7, 7], &proof)];
    for (n, layer) in layers.into_iter().enumerate() {
        route(
            &addr,
            n as u64,
            layer,
            Sends {
                stream: n == 0,
                recording: n == 1,
                monitor: n == 2,
            },
        );
    }
    wait(&addr, |s| s["programme"]["audio_encoders"] == 2);
    windows.push(tap(&addr, [1, 2, 4], &proof));
    levels.routes.stream.programme = false;
    adjust(&addr, 0, levels);
    windows.push(tap(&addr, [0, 2, 4], &proof));
    levels.routes.stream.programme = true;
    levels.routes.monitor.programme = false;
    adjust(&addr, 1, levels);
    windows.push(tap(&addr, [1, 2, 0], &proof));
    levels.mute_all = true;
    adjust(&addr, 2, levels);
    windows.push(tap(&addr, [0, 0, 0], &proof));
    levels = Levels::default();
    adjust(&addr, 3, levels);
    for (n, layer) in layers.into_iter().enumerate() {
        route(&addr, n as u64 + 3, layer, Sends::default());
    }
    windows.push(tap(&addr, [7, 7, 7], &proof));
    let recording = finish(&mut worker, &addr, root);
    wait_exit(&mut sink);
    let network = root.join("network.flv");
    if let Some(path) = &proof {
        std::fs::copy(&network, path.join("network.flv")).unwrap();
        std::fs::copy(&recording, path.join("recording.flv")).unwrap();
    }
    let net = audio(&network);
    let disk = audio(&recording);
    let first = origin * 48 + (seconds(&packets(&network, "a")[0]) * 48000.).round() as u64;
    let local = packets(&recording, "v");
    let sent = packets(&network, "v");
    assert!(sent.len() > 100);
    for (n, p) in sent.iter().enumerate() {
        assert_eq!(p["data_hash"], local[n + origin as usize / 40]["data_hash"]);
    }
    let mut results = vec![];
    for w in windows {
        let stream = spectrum(&net, (w.sample - first) as usize);
        let recording = spectrum(&disk, w.sample as usize);
        let info = json!({"sample":w.sample,"stream":stream,"recording":recording,"monitor":w.monitor,"expected":w.masks});
        eprintln!("{info}");
        results.push(info);
        verify(stream, w.masks[0]);
        verify(recording, w.masks[1]);
    }
    if let Some(path) = proof {
        let result =
            json!({"frequencies":FREQ,"frames":sent.len(),"origin_ms":origin,"phases":results});
        std::fs::write(
            path.join("routes.json"),
            serde_json::to_vec_pretty(&result).unwrap(),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "Windows Media Foundation and FFmpeg, one local receiver with private audio recording"]
fn private_recording_started_late_can_pause_resume_and_restart_without_leaking() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let evidence = proof();
    let (mut scene, _) = setup(root);
    for (i, layer) in scene.layers.iter_mut().enumerate() {
        let Input::Media { clip } = &mut layer.input else {
            unreachable!()
        };
        clip.sends = Sends {
            stream: i == 0,
            recording: i == 1,
            monitor: i == 2,
        };
    }
    let mut start = config(root, &scene, Levels::default());
    let spec = start.as_object_mut().unwrap().remove("recording").unwrap();
    let target = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let url = format!("rtmp://{target}/live");
    let mut sink = receiver(&format!("{url}/check"), root, "healthy");
    let (mut worker, addr) = start_executable(
        &exe(),
        root,
        json!([
            {"id":"wide","server":url,"stream_key":"check","canvas":"landscape"}
        ]),
        start,
    );
    let ready = wait(&addr, |s| {
        s["destinations"][0]["state"] == "sending"
            && s["scene"]["media_sample"].as_u64().unwrap_or(0) > 65000
    });
    assert_eq!(ready["programme"]["audio_encoders"], 1);
    let cmd = |mut c: Value| {
        c["session_id"] = ID.into();
        let reply = admin(&addr, c);
        assert!(reply["error"].is_null(), "{reply}");
    };
    let begin = || {
        cmd(json!({"command":"start_recording","recording":spec}));
        wait(&addr, |s| {
            s["recording"]["state"] == "recording"
                && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 950
        });
    };
    begin();
    cmd(json!({"command":"pause_recording","paused":true}));
    wait(&addr, |s| s["recording"]["state"] == "paused");
    tap(&addr, [1, 2, 4], &evidence);
    cmd(json!({"command":"pause_recording","paused":false}));
    wait(&addr, |s| s["recording"]["parts"] == 2);
    tap(&addr, [1, 2, 4], &evidence);
    cmd(json!({"command":"stop_recording"}));
    wait(&addr, |s| {
        s["recording"]["state"] == "stopped" && s["programme"]["audio_encoders"] == 1
    });
    begin();
    let last = wait(&addr, |s| s["programme"]["audio_encoders"] == 2);
    assert_eq!(
        last["destinations"][0]["connection"],
        ready["destinations"][0]["connection"]
    );
    finish(&mut worker, &addr, root);
    wait_exit(&mut sink);
    let history = orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(history.recordings.len(), 3);
    let mut bands = vec![];
    for (i, part) in history.recordings.iter().enumerate() {
        assert!(part.complete);
        let path = Path::new(&part.path);
        let pcm = audio(path);
        let f = spectrum(&pcm, 4800);
        verify(f, 2);
        bands.push(f);
        if let Some(out) = &evidence {
            std::fs::copy(path, out.join(format!("part-{i}.flv"))).unwrap();
        }
    }
    let path = root.join("healthy.flv");
    let pcm = audio(&path);
    let video = packets(&path, "v");
    assert!(
        video
            .windows(2)
            .all(|w| (seconds(&w[1]) - seconds(&w[0]) - 0.04).abs() < 0.001)
    );
    let mut windows = 0;
    for t in (4800..pcm.len() - 9600).step_by(9600) {
        verify(spectrum(&pcm, t), 1);
        windows += 1;
    }
    assert!(windows > 20);
    let result = json!({"recorded_bands":bands,"continuous_windows":windows,"frames":video.len()});
    eprintln!("{result}");
    if let Some(out) = evidence {
        std::fs::copy(path, out.join("healthy.flv")).unwrap();
        std::fs::write(out.join("restart.json"), result.to_string()).unwrap();
    }
}

#[test]
#[ignore = "requires local Windows Chinese voice, FFmpeg and a loopback RTMP receiver"]
fn mixed_speech_switches_between_stream_and_recording_while_monitor_solos() {
    use super::host::audio_levels;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let evidence = proof();
    let asset = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    let mut scene = Scene::new(1, "讲解".into());
    let mut bed = super::media::generate(
        &ImageStore::new(&root.join(crate::WORKER_PROFILE)),
        root,
        "wav",
    );
    bed.repeat = true;
    scene.add(Input::Media { clip: bed }).unwrap();
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    let mut levels = Levels {
        duck_background: true,
        ..Levels::default()
    };
    levels.routes.stream.presenter = false;
    levels.routes.recording.programme = false;
    levels.routes.monitor.programme = false;
    let mut cfg = config(root, &scene, levels);
    cfg["session"]["actor_key"] = json!("orange-duck");
    cfg["scene_host"] = json!({"name":"小橙","asset":asset});
    let target = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let url = format!("rtmp://{target}/live");
    let mut sink = receiver(&format!("{url}/check"), root, "stream");
    let (mut worker, addr) = start_executable(
        &exe(),
        root,
        json!([
            {"id":"wide","server":url,"stream_key":"check","canvas":"landscape"}
        ]),
        cfg,
    );
    let ready = wait(&addr, |s| {
        s["destinations"][0]["state"] == "sending"
            && s["scene"]["renderer_pid"].is_number()
            && s["recording"]["state"] == "recording"
    });
    let take = |id: &str| {
        let ack = admin(
            &addr,
            json!({"command":"speak","session_id":ID,"request_id":id,
            "text":"欢迎来到橙子直播工作台。现在请大家听一段中文讲解。今天的节目会介绍几个新的功能。"}),
        );
        assert!(ack["generation"].is_u64(), "{ack}");
        wait(&addr, |s| {
            s["cue"]["generation"] == ack["generation"] && s["cue"]["state"] == "speaking"
        });
        let (header, mut socket) = super::listening::subscribe(&addr, CONTROL_KEY, ID);
        assert_eq!(header["monitor"], VERSION);
        let mut start = 0;
        let mut bytes = vec![];
        for i in 0..32 {
            let block = Block::read(&mut socket).unwrap();
            if i == 0 {
                start = block.sample;
            }
            assert_eq!(block.sample, start + i * 1920);
            bytes.extend(block.pcm.iter().flat_map(|v| v.to_le_bytes()));
        }
        if let Some(out) = &evidence {
            std::fs::write(out.join(format!("{id}.s16le")), &bytes).unwrap();
        }
        let result = (start + 14400, audio_levels(&bytes, 14400, 38400));
        assert_eq!(
            admin(&addr, json!({"command":"interrupt","session_id":ID}))["interrupted"],
            true
        );
        result
    };
    let first = take("voice-in-recording");
    levels.routes.stream.presenter = true;
    levels.routes.stream.programme = false;
    levels.routes.recording.presenter = false;
    levels.routes.recording.programme = true;
    levels.routes.monitor.presenter = false;
    levels.routes.monitor.programme = true;
    adjust(&addr, 0, levels);
    let second = take("voice-in-stream");
    levels.routes.stream.presenter = false;
    levels.routes.stream.programme = true;
    levels.routes.monitor.presenter = true;
    levels.routes.monitor.programme = false;
    adjust(&addr, 1, levels);
    let third = take("voice-local-only");
    let file = finish(&mut worker, &addr, root);
    wait_exit(&mut sink);
    let network = root.join("stream.flv");
    let origin = ready["destinations"][0]["source_origin_ms"]
        .as_u64()
        .unwrap()
        * 48
        + (seconds(&packets(&network, "a")[0]) * 48000.).round() as u64;
    let read = |path: &Path| decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let net = read(&network);
    let disk = read(&file);
    let measurements = [first, second, third].map(|(sample, monitor)| {
        [
            audio_levels(&net, sample - origin, 38400),
            audio_levels(&disk, sample, 38400),
            monitor,
        ]
    });
    eprintln!("{measurements:?}");
    if let Some(out) = evidence {
        std::fs::copy(network, out.join("stream.flv")).unwrap();
        std::fs::copy(file, out.join("recording.flv")).unwrap();
        std::fs::write(
            out.join("voice.json"),
            json!({"order":["stream","recording","monitor"],"measurements":measurements})
                .to_string(),
        )
        .unwrap();
    }
    for (phase, outputs) in measurements.iter().enumerate() {
        for (position, &(bed, voice)) in outputs.iter().enumerate() {
            let expect_bed = [
                [true, false, false],
                [false, true, true],
                [true, true, false],
            ];
            if expect_bed[phase][position] {
                assert!((3800.0..4300.0).contains(&bed) && voice < 80.);
            } else {
                assert!(bed < 600. && voice > 600.);
            }
        }
    }
}

#[test]
#[ignore = "Windows Media Foundation and FFmpeg, synthetic inputs only"]
fn local_only_uses_recording_selection_with_no_publish_target() {
    let dir = tempfile::tempdir().unwrap();
    let (mut scene, layers) = setup(dir.path());
    for (n, layer) in scene.layers.iter_mut().enumerate() {
        let Input::Media { clip } = &mut layer.input else {
            unreachable!()
        };
        clip.sends = Sends {
            stream: n == 0,
            recording: n == 1,
            monitor: n == 2,
        };
    }
    let (mut worker, addr) = start_executable(
        &exe(),
        dir.path(),
        json!([]),
        config(dir.path(), &scene, Levels::default()),
    );
    let s = wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1000
    });
    assert!(s["destinations"].as_array().unwrap().is_empty());
    assert_eq!(s["programme"]["audio_encoders"], 1);
    let a = tap(&addr, [1, 2, 4], &None);
    route(
        &addr,
        0,
        layers[1],
        Sends {
            stream: false,
            recording: false,
            monitor: false,
        },
    );
    let b = tap(&addr, [1, 0, 4], &None);
    let path = finish(&mut worker, &addr, dir.path());
    let disk = audio(&path);
    for w in [a, b] {
        verify(spectrum(&disk, w.sample as usize), w.masks[1]);
    }
}

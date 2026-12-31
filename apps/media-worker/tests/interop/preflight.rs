use super::*;
use orange_program::{
    preflight::{Report, Status},
    scene::{ImageStore, Input, Scene},
};
const ID: &str = "ee77112233445566778899aabbccddee";
fn exe() -> PathBuf {
    std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")))
}
fn evidence(name: &str) -> Option<PathBuf> {
    std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").map(|root| {
        let out = PathBuf::from(root).join(format!(
            "{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::create_dir_all(&out).unwrap();
        eprintln!("{name} evidence: {}", out.display());
        out
    })
}
pub(super) fn probe(root: &Path, config: &Value) -> Report {
    let mut child = Command::new(exe())
        .arg("--preflight")
        .env("LOCALAPPDATA", root)
        .env("HOME", root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        "{}",
        json!({"preflight":config})
    )
    .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for part in [&out.stdout, &out.stderr] {
        let text = String::from_utf8_lossy(part);
        for secret in [
            "private-folder",
            "private-stream",
            "private-server",
            "private-ingest",
            "private-device",
            CONTROL_KEY,
            ID,
        ] {
            assert!(!text.contains(secret), "unexpected private data");
        }
    }
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
#[ignore = "requires the packaged Windows video and audio encoders and local FFmpeg"]
fn probes_real_encoders_and_assets_without_starting_a_session_or_publishing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let recording = root.join("private-folder");
    std::fs::create_dir(&recording).unwrap();
    let dest = TcpListener::bind("127.0.0.1:0").unwrap();
    dest.set_nonblocking(true).unwrap();
    let server = format!("rtmp://{}/private-server", dest.local_addr().unwrap());
    let mut cfg = json!({"listen":"127.0.0.1:0","control_listen":"127.0.0.1:0","control_token":CONTROL_KEY,
        "app":"live","stream_key":"private-ingest","destinations":[
            {"id":"wide","server":server,"stream_key":"private-stream","canvas":"landscape"},
            {"id":"tall","server":server,"stream_key":"private-stream-2","canvas":"portrait"}],
        "recording":{"directory":recording,"canvas":"landscape","segment_seconds":60},
        "session":{"id":ID,"room_id":1,"revision":1,"title":"private-folder","actor_key":"scene"},
        "mix":{},"test_pattern":{"tone":true}});
    let mut reports = json!({});
    let ready = probe(root, &cfg);
    assert!(ready.ready(), "{ready:?}");
    let plan = ready.audio.as_ref().unwrap();
    let capacity = ready.capacity.unwrap();
    assert_eq!((capacity.destinations, capacity.loopback), (2, 2));
    assert_eq!(capacity.video_kbps, Some(2500));
    let estimate = capacity.estimate(60, 0).unwrap();
    assert_eq!(estimate.total_kbps, 5192);
    assert_eq!(estimate.network_bytes, 0);
    assert_eq!(estimate.recording_bytes, Some(1_168_200_000));
    assert!(capacity.recording.unwrap().usable_bytes.is_some());
    assert!(
        plan.stream.as_ref().unwrap().tone
            && plan.recording.as_ref().unwrap().tone
            && plan.monitor.tone
    );
    assert!(
        ready
            .checks
            .iter()
            .any(|c| c.label == "编码器" && c.detail.contains("2 种"))
    );
    reports["dual"] = json!(ready);
    let mut cover = Scene::new(4, "private-folder".into());
    let mut local = cfg.clone();
    local["local_backup"] = json!(cover);
    let result = probe(root, &local);
    assert!(
        result.ready()
            && result
                .checks
                .iter()
                .any(|e| e.label == "静音备用场景" && e.status == Status::Pass),
        "{result:?}"
    );
    cover
        .add(Input::Image {
            digest: "e".repeat(64),
            stretch: false,
        })
        .unwrap();
    local["local_backup"] = json!(cover);
    let missing = probe(root, &local);
    assert!(
        !missing.ready()
            && missing
                .checks
                .iter()
                .any(|e| e.label == "静音备用场景" && e.status == Status::Failed)
    );
    reports["missing_backup"] = json!(missing);
    #[cfg(windows)]
    {
        use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};
        let mut free = 0;
        unsafe {
            GetDiskFreeSpaceExW(
                &HSTRING::from(recording.as_os_str()),
                Some(&mut free),
                None,
                None,
            )
            .unwrap();
        }
        let reserve = orange_program::recording::MAX_RESERVE_MIB;
        if free < u64::from(reserve) * orange_program::recording::MIB {
            let mut limited = cfg.clone();
            limited["recording"]["reserve_mib"] = json!(reserve);
            let low = probe(root, &limited);
            assert!(low.failure().is_some_and(|e| e.contains("预留")), "{low:?}");
            assert!(std::fs::read_dir(&recording).unwrap().next().is_none());
            reports["reserve"] = json!(low);
        }
    }
    let mut invalid = cfg.clone();
    invalid["destinations"][1]["stream_key"] = "private-stream".into();
    let duplicate = probe(root, &invalid);
    assert!(duplicate.failure().unwrap().contains("重复"));
    reports["duplicate"] = json!(duplicate);
    let mut invalid = cfg.clone();
    invalid["listen"] = json!(dest.local_addr().unwrap());
    invalid["recording"]["directory"] = json!(root.join("missing"));
    invalid["mix"]["microphone"] = "private-device".into();
    let failed = probe(root, &invalid);
    for label in ["本机端口", "录像目录", "麦克风"] {
        assert!(
            failed
                .checks
                .iter()
                .any(|c| c.label == label && c.status == Status::Failed),
            "{failed:?}"
        );
    }
    reports["invalid"] = json!(failed);
    let mut scene = Scene::new(1, "测试".into());
    let store = ImageStore::new(&root.join(crate::WORKER_PROFILE));
    let clip = super::media::generate(&store, root, "wav");
    let file = store.media_path(&clip.file).unwrap();
    scene.add(Input::Media { clip }).unwrap();
    scene
        .add(Input::Text {
            text: "开播前检查".into(),
            rgb: [255; 3],
            size: 36,
        })
        .unwrap();
    cfg.as_object_mut().unwrap().remove("test_pattern");
    cfg["scene"] = json!(scene);
    cfg["destinations"] = json!([]);
    let local = probe(root, &cfg);
    assert!(local.ready(), "{local:?}");
    let local_estimate = local.capacity.unwrap().estimate(60, 0).unwrap();
    assert_eq!(local_estimate.total_kbps, 0);
    assert_eq!(local_estimate.recording_bytes, estimate.recording_bytes);
    let plan = local.audio.as_ref().unwrap();
    assert!(plan.stream.is_none() && plan.recording.as_ref().unwrap().media.len() == 1);
    reports["local"] = json!(local);
    let mut avatar = cfg.clone();
    avatar.as_object_mut().unwrap().remove("scene");
    avatar["native"] = json!({"name":"小橙","asset":{"source":"builtin","id":"orange-duck"}});
    let host = probe(root, &avatar);
    assert!(
        host.ready()
            && host
                .checks
                .iter()
                .any(|c| c.label == "形象" && c.status == Status::Pass),
        "{host:?}"
    );
    reports["host"] = json!(host);
    let mut visual = cfg.clone();
    let asset = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    let mut scene = Scene::new(6, "静默角色".into());
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    visual["scene"] = json!(scene);
    visual["scene_host"] = json!({"asset":asset,"visual_only":true});
    let still = probe(root, &visual);
    assert!(still.ready(), "{still:?}");
    assert!(
        still
            .checks
            .iter()
            .any(|c| c.label == "形象" && c.status == Status::Pass)
    );
    assert!(!still.checks.iter().any(|c| c.label == "中文语音"));
    let plan = still.audio.as_ref().unwrap();
    assert!(plan.stream.is_none() && plan.recording.as_ref().unwrap().silent());
    assert!(plan.monitor.silent());
    reports["visual_only"] = json!(still);
    let mut missing = Scene::new(3, "未选来源".into());
    missing
        .add(Input::Capture {
            standby_on_loss: false,
            source: orange_program::scene::capture::Kind::Window,
            target: None,
            stretch: false,
        })
        .unwrap();
    let mut unbound = cfg.clone();
    unbound["scene"] = json!(missing);
    let mismatch = probe(root, &unbound);
    assert!(mismatch.failure().unwrap().contains("来源"));
    reports["unbound"] = json!(mismatch);
    std::fs::write(file, b"corrupted test asset").unwrap();
    let corrupt = probe(root, &cfg);
    assert!(corrupt.failure().unwrap().contains("场景"));
    reports["corrupt"] = json!(corrupt);
    cfg.as_object_mut().unwrap().remove("scene");
    cfg.as_object_mut().unwrap().remove("mix");
    cfg["recording"]["canvas"] = Value::Null;
    let external = probe(root, &cfg);
    assert!(external.audio.is_none());
    let external_capacity = external.capacity.unwrap();
    assert!(external_capacity.estimate(60, 0).is_none());
    assert_eq!(
        external_capacity
            .estimate(60, 3000)
            .unwrap()
            .recording_bytes,
        Some(1_350_000_000)
    );
    assert!(
        external.ready()
            && external
                .checks
                .iter()
                .any(|c| c.label == "外部输入" && c.status == Status::Warning)
    );
    reports["external"] = json!(external);
    assert_eq!(std::fs::read_dir(&recording).unwrap().count(), 0);
    assert!(matches!(dest.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
    assert!(orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).is_err());
    if let Some(out) = evidence("preflight") {
        std::fs::write(
            out.join("checks.json"),
            serde_json::to_vec_pretty(&reports).unwrap(),
        )
        .unwrap();
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
#[ignore = "packaged worker, offline estimates only, no real destinations"]
fn estimates_network_and_storage_before_publishing() {
    eprintln!("Orange check > capacity review");
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let folder = root.join("private-folder");
    std::fs::create_dir(&folder).unwrap();
    let gate = TcpListener::bind("127.0.0.1:0").unwrap();
    gate.set_nonblocking(true).unwrap();
    let server = format!("rtmp://{}/private-server", gate.local_addr().unwrap());
    let mut many = json!({"listen":"127.0.0.1:0","app":"live","stream_key":"private-ingest",
        "session":{"id":ID,"room_id":1,"revision":1,"title":"private-folder","actor_key":"test_pattern"},
        "control_token":CONTROL_KEY,"test_pattern":{"tone":false},
        "recording":{"directory":folder,"canvas":"landscape","segment_seconds":60}});
    // Frozen addresses only. Never launch this synthetic configuration.
    many["destinations"] = json!(
        (0..16)
            .map(|n| json!({
                "id":format!("dest-{n}"),"canvas":if n%2==0{"landscape"}else{"portrait"},
                "server":if n==0{server.as_str()}else{"rtmps://private-server.invalid/live"},
                "stream_key":format!("private-stream-{n}")
            }))
            .collect::<Vec<_>>()
    );
    let full = probe(root, &many);
    assert!(full.ready(), "{full:?}");
    let plan = full.capacity.unwrap();
    assert_eq!((plan.destinations, plan.loopback), (16, 1));
    let usage = plan.estimate(240, 0).unwrap();
    assert_eq!((usage.total_kbps, usage.network_kbps), (41536, 38940));
    assert_eq!(usage.recording_bytes, Some(4_672_800_000));
    assert_eq!(usage.network_bytes, 70_092_000_000);
    assert!(matches!(gate.accept(), Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    assert!(orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).is_err());
    println!(
        "Capacity review {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"destinations":plan.destinations,
        "loopback":plan.loopback,"total_kbps":usage.total_kbps,"network_kbps":usage.network_kbps,
        "minutes":240,"network_bytes":usage.network_bytes,"recording_bytes":usage.recording_bytes})
    );
}

#[cfg(any(windows, target_os = "macos"))]
// Read the actual dedicated monitor feed. No playback device is opened.
fn review_monitor(addr: &str) -> Value {
    use orange_program::monitor_feed::{Block, RATE, SAMPLES, VERSION};
    let (header, mut reader) = super::listening::subscribe(addr, CONTROL_KEY, ID);
    assert_eq!(header["monitor"], VERSION);
    assert_eq!(header["session_id"], ID);
    assert_eq!(header["canvas"], "landscape");
    assert_eq!(header["rate"], RATE);
    assert_eq!(header["block_samples"], SAMPLES);
    assert!(header["tap"].is_null());
    let mut first = None;
    let mut peak = 0;
    let mut heard = 0;
    let blocks = 75u64;
    for i in 0..blocks {
        let block = Block::read(&mut reader).unwrap();
        let start = *first.get_or_insert(block.sample);
        assert_eq!(block.sample, start + i * SAMPLES as u64);
        let level = block.pcm.iter().map(|v| v.unsigned_abs()).max().unwrap();
        if level > 500 {
            heard += 1;
        }
        peak = peak.max(level);
    }
    eprintln!("Route monitor {blocks} {heard} {peak}");
    assert!(heard >= 2);
    json!({"rate":RATE,"blocks":blocks,"samples":blocks*SAMPLES as u64,
        "audible_blocks":heard,"peak":peak})
}

#[test]
#[ignore = "packaged native workers, local RTMP, bundled synthetic media, no devices"]
fn audio_review_matches_decoded_stream_and_recording() {
    eprintln!("Orange check > route rehearsal");
    use super::pattern::{start_executable, wait_exit};
    use orange_program::scene::media::Clip;
    let home = tempfile::tempdir().unwrap();
    let peer = tempfile::tempdir().unwrap();
    let dir = home.path();
    let store = ImageStore::new(&dir.join(crate::WORKER_PROFILE));
    let mut clip = Clip::new(
        store
            .import_clip(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../crates/capture/tests/media/pulses.mp4")
                    .as_path(),
            )
            .unwrap(),
    );
    clip.repeat = true;
    clip.sends.recording = false;
    let mut scene = Scene::new(1, "private-folder".into());
    let id = scene.add(Input::Media { clip }).unwrap();
    scene.layers[0].portrait.visible = false;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let remote = listener.local_addr().unwrap();
    let session =
        json!({"id":ID,"room_id":1,"revision":1,"actor_key":"scene","title":"private-folder"});
    let cfg = json!({"session":session,"scene":scene,"listen":"127.0.0.1:0","control_listen":"127.0.0.1:0",
        "control_token":CONTROL_KEY,"app":"live","stream_key":"private-ingest",
        "destinations":[{"id":"tall","server":format!("rtmp://{remote}/live"),"stream_key":"unused","canvas":"portrait"}],
        "recording":{"directory":dir,"canvas":"landscape","container":"mp4","segment_seconds":120}});
    let report = probe(dir, &cfg);
    assert!(report.ready(), "{report:?}");
    let plan = report.audio.as_ref().unwrap();
    assert_eq!(plan.stream.as_ref().unwrap().media, [id]);
    assert!(plan.recording.as_ref().unwrap().silent());
    assert_eq!(plan.monitor.media, [id]);
    for label in ["隐藏画面仍有音轨", "声音检查", "声音去向"] {
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.label == label && c.status == Status::Warning)
        );
    }
    assert!(matches!(listener.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
    // Inspect the same file as a clean-only overlay. The source remains
    // audible on the recording bus unless the operator clears its send.
    let mut clean = cfg.clone();
    let Input::Media { clip } = &mut scene.layers[0].input else {
        unreachable!()
    };
    clip.sends.recording = true;
    scene.layers[0].overlay = true;
    clean["scene"] = json!(scene);
    clean["destinations"] = json!([]);
    clean["recording"]["clean"] = json!(true);
    let rehearsal = probe(dir, &clean);
    assert!(rehearsal.ready(), "{rehearsal:?}");
    assert_eq!(
        rehearsal
            .audio
            .as_ref()
            .unwrap()
            .recording
            .as_ref()
            .unwrap()
            .media,
        [id]
    );
    assert!(
        rehearsal
            .checks
            .iter()
            .any(|check| check.status == Status::Warning
                && check.label == "隐藏画面仍有音轨"
                && check.detail.contains("录像"))
    );
    assert!(matches!(listener.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
    drop(listener);
    eprintln!("Orange check > route receiver");
    let (mut sink, listen) = start_executable(
        &exe(),
        peer.path(),
        json!([]),
        json!({
            "session":session,"listen":remote.to_string(),
            "recording":{"directory":peer.path(),"canvas":null,"container":"mp4","segment_seconds":120}
        }),
    );
    eprintln!("Orange check > route source");
    let (mut source, control) = start_executable(&exe(), dir, json!([]), cfg);
    let initial = await_status(&control, |s| s["programme"]["video_encoders"] == 2);
    observation::report(&initial);
    eprintln!("Orange check > route monitor");
    let monitor = review_monitor(&control);
    await_status(&listen, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 4100
    });
    let live = admin(&control, json!({"command":"snapshot"}));
    observation::report(&live);
    let lanes = live["programme"]["encoder_health"].as_array().unwrap();
    let timing = |canvas: &str| &lanes.iter().find(|v| v["canvas"] == canvas).unwrap()["timing"];
    let local = lanes.iter().find(|l| l["canvas"] == "landscape").unwrap();
    assert_eq!(local["role"], "recording");
    assert!(
        lanes.iter().all(|l| l["skipped"] == 0),
        "encoder skipped a live picture"
    );
    let pending = local["file_pending"].as_bool().unwrap();
    assert_eq!(
        local["file_waits"].as_u64().unwrap(),
        local["file_completed"].as_u64().unwrap() + u64::from(pending)
    );
    let portrait = timing("portrait");
    let landscape = timing("landscape");
    let opening = &portrait["opening"];
    let reused = portrait["reused"].as_u64().unwrap();
    assert!(landscape["opening"].is_null());
    #[cfg(target_os = "macos")]
    {
        assert_eq!(opening["renders"], 1);
        assert_eq!(opening["frames"], 25);
        assert_eq!(opening["ready"], true);
        assert!(reused >= 25);
    }
    let stop = |addr: &str| {
        assert_eq!(
            admin(addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
            true
        );
    };
    eprintln!("Orange check > route shutdown");
    stop(&control);
    wait_exit(&mut source);
    await_status(&listen, |s| s["source"] == "idle");
    stop(&listen);
    wait_exit(&mut sink);
    let inspect = |path: &Path, portrait: bool| {
        let log = orange_sessions::record(&path.join(crate::WORKER_PROFILE), 1, ID).unwrap();
        eprintln!(
            "Route recording {} {} {}",
            u8::from(portrait),
            log.recordings.len(),
            log.recordings.iter().filter(|f| f.complete).count()
        );
        assert_eq!(log.recordings.len(), 1);
        let file = &log.recordings[0];
        assert!(file.complete);
        let mut reader = orange_capture::player::Review::open(Path::new(&file.path), 0).unwrap();
        let mut peak = 0;
        let mut blocks = 0;
        let mut pictures = 0;
        let mut distinct = 0;
        let mut previous = None;
        let mut marker = None;
        while let Some(block) = reader.read().unwrap() {
            peak = peak.max(block.pcm.iter().map(|n| n.unsigned_abs()).max().unwrap());
            blocks += 1;
            if let Some(image) = block.image
                && previous
                    .as_ref()
                    .is_none_or(|prev| !std::sync::Arc::ptr_eq(prev, &image))
            {
                let (w, h) = image.dimensions();
                assert_eq!(w < h, portrait);
                if portrait {
                    // Only the authored dark background belongs on the public portrait.
                    assert!(
                        image
                            .pixels()
                            .step_by(97)
                            .all(|p| p[0] < 65 && p[1] < 75 && p[2] < 90)
                    );
                } else {
                    let flash = image.get_pixel(w / 2, h * 15 / 16)[0] > 175;
                    if marker.is_some_and(|last| last != flash) {
                        distinct += 1;
                    }
                    marker = Some(flash);
                }
                previous = Some(image);
                pictures += 1;
            }
        }
        eprintln!(
            "Route decode {} {blocks} {pictures} {peak} {distinct}",
            u8::from(portrait)
        );
        assert!(blocks > 80 && pictures > 80);
        if !portrait {
            assert!(distinct >= 4, "missing motion in the recorded clip");
        }
        (peak, pictures, distinct)
    };
    eprintln!("Orange check > route local decode");
    let (recorded, local_frames, flashes) = inspect(dir, false);
    eprintln!("Orange check > route remote decode");
    let (streamed, remote_frames, _) = inspect(peer.path(), true);
    assert_eq!(recorded, 0);
    assert!(streamed > 500);
    println!(
        "Audio routes {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"arch":std::env::consts::ARCH,
        "os":std::env::consts::OS,"audio":plan,"hidden_video_warning":true,
        "clean_overlay_warning":true,"monitor":monitor,
        "local_frames":local_frames,"remote_frames":remote_frames,"flash_changes":flashes,
        "file_waits":local["file_waits"],"file_completed":local["file_completed"],
        "file_pending":pending,"encoder_skips":0,
        "portrait_opening":opening,"portrait_reused":reused,"landscape_live":true,"portrait_hidden":true,
        "preflight_connections":0,"recorded_peak":recorded,"streamed_peak":streamed})
    );
}

fn await_status(addr: &str, accept: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(25);
    loop {
        let state = admin(addr, json!({"command":"snapshot"}));
        assert_ne!(state["source"], "failed", "{state}");
        if accept(&state) {
            return state;
        }
        assert!(Instant::now() < end, "{state}");
        std::thread::sleep(Duration::from_millis(45));
    }
}
#[test]
#[ignore = "two Windows loopback FFmpeg receivers with a controlled outage"]
fn quality_counts_missing_video_by_sequence_without_affecting_the_healthy_output() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let sockets = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = sockets
        .each_ref()
        .map(|s| format!("rtmp://{}/live", s.local_addr().unwrap()));
    drop(sockets);
    let mut good = receiver(&format!("{}/play", servers[0]), root, "healthy");
    let broken = receiver(&format!("{}/play", servers[1]), root, "before");
    let (mut worker, addr) = super::pattern::start_executable(
        &exe(),
        root,
        json!([
            {"id":"a","server":servers[0],"stream_key":"play","canvas":"landscape"},
            {"id":"b","server":servers[1],"stream_key":"play","canvas":"portrait"}
        ]),
        json!({"test_pattern":{"tone":true},"session":{"id":ID,"room_id":1,"revision":1,"title":"监测","actor_key":"test_pattern"},
        "recording":{"directory":root,"canvas":"landscape","segment_seconds":60}}),
    );
    let sending = |s: &Value| {
        s["destinations"].as_array().is_some_and(|d| {
            d.len() == 2
                && d.iter().all(|o| {
                    o["state"] == "sending"
                        && o["quality"]["media_kbps"].as_u64().unwrap_or(0) > 0
                        && o["quality"]["video_fps"].as_f64().unwrap_or(0.) > 0.
                })
        })
    };
    let before = await_status(&addr, sending);
    drop(broken);
    let failure = await_status(&addr, |s| {
        s["destinations"][1]["quality"]["retries"]
            .as_u64()
            .unwrap_or(0)
            > 0
    });
    std::thread::sleep(Duration::from_millis(1700));
    let mut recovered = receiver(&format!("{}/play", servers[1]), root, "after");
    let after = await_status(&addr, |s| {
        sending(s) && s["destinations"][1]["connection"] != before["destinations"][1]["connection"]
    });
    assert_eq!(
        after["destinations"][0]["connection"],
        before["destinations"][0]["connection"]
    );
    assert_eq!(after["destinations"][0]["quality"]["skipped_frames"], 0);
    assert!(
        after["destinations"][1]["quality"]["skipped_frames"]
            .as_u64()
            .unwrap()
            > 35
    );
    assert!(after["recording"]["peak_queued_bytes"].as_u64().unwrap() > 0);
    for o in after["destinations"].as_array().unwrap() {
        assert!(o["progress_age_ms"].as_u64().unwrap() < 3000);
    }
    admin(&addr, json!({"command":"shutdown","session_id":ID}));
    for p in [&mut worker, &mut good, &mut recovered] {
        super::pattern::wait_exit(p);
    }
    let video = packets(&root.join("healthy.flv"), "v");
    assert!(
        video
            .windows(2)
            .all(|p| (seconds(&p[1]) - seconds(&p[0]) - 0.04).abs() < 0.001)
    );
    let resumed = packets(&root.join("after.flv"), "v");
    assert!(resumed[0]["flags"].as_str().unwrap().contains('K'));
    let data = json!({"before":before["destinations"],"retry":failure["destinations"],"after":after["destinations"],
        "queue_peak_bytes":after["recording"]["peak_queued_bytes"],"healthy_frames":video.len(),"resumed_frames":resumed.len()});
    eprintln!("{data}");
    if let Some(out) = evidence("quality") {
        for name in ["healthy.flv", "after.flv"] {
            std::fs::copy(root.join(name), out.join(name)).unwrap();
        }
        std::fs::write(
            out.join("quality.json"),
            serde_json::to_vec_pretty(&data).unwrap(),
        )
        .unwrap();
    }
}

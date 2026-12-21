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
fn probe(root: &Path, config: &Value) -> Report {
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

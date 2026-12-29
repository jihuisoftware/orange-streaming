use super::*;
use std::path::Path;

#[test]
fn passthrough_is_separate_from_the_scene_and_uses_one_time_secrets() {
    let root = tempfile::tempdir().unwrap();
    let mut editor = editor(root.path());
    let mut panel = Panel::new(&mut editor).unwrap();
    panel.external = true;
    editor.demo_audio();
    panel.profile.bitrate_kbps = 0;
    panel.backup.selected = Some(Deck::default().current().clone());
    panel.recording = Some(default_recording(root.path().into()));
    let session = nonce().unwrap();
    let first = panel.config(&editor, &session).unwrap();
    let next = panel.config(&editor, &session).unwrap();
    let key = first["stream_key"].as_str().unwrap();
    assert!(key != session && key != panel.token && first["stream_key"] != next["stream_key"]);
    assert_eq!(panel.freeze(&editor, &session, key).unwrap(), first);
    assert!(panel.freeze(&editor, &session, &session).is_err());
    for field in [
        "scene",
        "mix",
        "video",
        "scene_host",
        "captures",
        "local_backup",
    ] {
        assert!(first.get(field).is_none());
    }
    assert!(first["recording"]["canvas"].is_null());
    assert_eq!(first["listen"], "127.0.0.1:0");
    panel
        .destinations
        .push(destination("127.0.0.1:12345", Canvas::Portrait));
    let both = panel.freeze(&editor, &session, key).unwrap();
    assert_ne!(first, both);
    assert!(both["destinations"][0]["canvas"].is_null());
    panel.recording = None;
    assert!(panel.config(&editor, &session).unwrap()["recording"].is_null());
    panel.external = false;
    assert!(panel.config(&editor, &session).is_err());
}

fn command(tool: &str) -> Command {
    Command::new(path("FFMPEG_BIN").join(format!("{tool}{}", std::env::consts::EXE_SUFFIX)))
}
fn generate(file: &Path, w: usize, h: usize, fps: usize) {
    let out = command("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            &format!("testsrc2=size={w}x{h}:rate={fps}"),
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=733:sample_rate=48000",
            "-t",
            "5",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            &fps.to_string(),
            "-sc_threshold",
            "0",
            "-bf",
            "0",
            "-c:a",
            "aac",
            "-b:a",
            "96k",
            "-f",
            "flv",
            "-n",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
fn publish(file: &Path, url: &str) -> Receiver {
    Receiver(
        command("ffmpeg")
            .args(["-v", "error", "-nostdin", "-re", "-i"])
            .arg(file)
            .args(["-map", "0:v", "-map", "0:a", "-c", "copy", "-f", "flv", url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    )
}
fn rejected(mut process: Receiver) {
    let end = Instant::now() + Duration::from_secs(4);
    loop {
        if let Some(status) = process.0.try_wait().unwrap() {
            assert!(!status.success());
            break;
        }
        assert!(Instant::now() < end, "unexpected publisher admission");
        thread::sleep(Duration::from_millis(30));
    }
}
fn probe(file: &Path) -> Value {
    let result = command("ffprobe")
        .args([
            "-v",
            "error",
            "-show_streams",
            "-show_packets",
            "-show_data_hash",
            "sha256",
            "-show_entries",
            "stream=codec_name,width,height,sample_rate:packet=codec_type,dts_time,flags,data_hash",
            "-of",
            "json",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(result.status.success());
    serde_json::from_slice(&result.stdout).unwrap()
}
fn verify(source: &Value, file: &Path, w: usize, h: usize, fps: usize) -> Value {
    let received = probe(file);
    let streams = received["streams"].as_array().unwrap();
    assert!(
        streams
            .iter()
            .any(|s| s["codec_name"] == "h264" && s["width"] == w && s["height"] == h)
    );
    assert!(
        streams
            .iter()
            .any(|s| s["codec_name"] == "aac" && s["sample_rate"] == "48000")
    );
    let mut result = json!({});
    for (kind, step) in [("video", 1. / fps as f64), ("audio", 1024. / 48000.)] {
        let packets = |info: &Value| {
            info["packets"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|p| p["codec_type"] == kind)
                .cloned()
                .collect::<Vec<_>>()
        };
        let original = packets(source);
        let payload = packets(&received);
        assert!(payload.len() >= 3 * fps);
        if kind == "video" {
            assert!(payload[0]["flags"].as_str().unwrap().contains('K'));
        }
        let first = payload[0]["dts_time"]
            .as_str()
            .unwrap()
            .parse::<f64>()
            .unwrap();
        for (n, packet) in payload.iter().enumerate() {
            let time = packet["dts_time"].as_str().unwrap().parse::<f64>().unwrap();
            assert!(
                (time - first - step * n as f64).abs() < 0.002,
                "{} {kind} packet {n}",
                file.display()
            );
            assert!(packet["data_hash"].as_str().unwrap().starts_with("SHA256:"));
        }
        assert!(
            original.windows(payload.len()).any(|window| window
                .iter()
                .zip(&payload)
                .all(|(a, b)| a["data_hash"] == b["data_hash"])),
            "{}: {kind} payload changed or skipped",
            file.display()
        );
        result[kind] = json!(payload.len());
    }
    let decoded = command("ffmpeg")
        .args(["-nostdin", "-xerror", "-v", "error", "-i"])
        .arg(file)
        .args(["-map", "0:v", "-map", "0:a", "-f", "null", "-"])
        .output()
        .unwrap();
    assert!(
        decoded.status.success(),
        "{}",
        String::from_utf8_lossy(&decoded.stderr)
    );
    result
}

#[test]
#[ignore = "packaged desktop media worker and isolated FFmpeg RTMP publishers and receivers"]
fn external_relay_reconnects_and_preserves_original_packets() {
    rounds(false)
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
#[ignore = "two disposable upstreams and a rejoined controller stopped via the profile utility"]
fn external_relay_recognizes_emergency_shutdown() {
    rounds(true)
}

fn rounds(emergency: bool) {
    let (dir, mut editor, mut panel) = prepare(if emergency {
        "passthrough-emergency"
    } else {
        "passthrough"
    });
    panel.external = true;
    editor.demo_audio();
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| p.local_addr().unwrap().to_string());
    drop(ports);
    panel.destinations = vec![
        destination(&servers[0], Canvas::Landscape),
        destination(&servers[1], Canvas::Portrait),
    ];
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let waiting = wait(run, |s| s["mode"] == "external" && s["source"] == "idle");
    assert!(waiting["mix"].is_null() && waiting["standby"].is_null() && waiting["scene"].is_null());
    let session = waiting["session_id"].as_str().unwrap().to_string();
    let (addr, key) = run.input().unwrap();
    assert!(addr.ip().is_loopback() && key != session);
    let key = key.to_owned();
    let url = format!("rtmp://{addr}/live/{key}");
    let _cleanup = background::Cleanup;
    let mut report = vec![];
    let formats = [(640, 360, 25), (360, 640, 30)];
    for (index, (w, h, fps)) in formats.into_iter().enumerate() {
        if index == 1 {
            background::detach(&mut panel);
            drop(panel);
            panel = background::reopen(&mut editor);
            assert!(panel.external && panel.destinations.len() == 2);
            assert!(panel.active.as_ref().unwrap().input() == Some((addr, key.as_str())));
        }
        let run = panel.active.as_ref().unwrap();
        let source = dir.join(format!("source-{index}.flv"));
        generate(&source, w, h, fps);
        if index == 0 {
            rejected(publish(&source, &format!("rtmp://{addr}/live/invalid")));
            let refused = wait(run, |s| s["ingest"]["error"] == "rejected");
            assert_eq!(refused["ingest"]["connections"], 0);
            assert!(movies(&dir).is_empty());
        }
        let mut sinks = [0, 1].map(|i| listen(&dir, &servers[i], &format!("out-{index}-{i}")));
        thread::sleep(Duration::from_millis(350));
        let mut upstream = publish(&source, &url);
        let active = wait(run, |s| {
            s["source"] == "publishing"
                && s["ingest"]["connections"] == index + 1
                && s["ingest"]["video_packets"].as_u64().unwrap_or(0) > 10
                && s["destinations"]
                    .as_array()
                    .is_some_and(|d| d.len() == 2 && d.iter().all(|o| o["state"] == "sending"))
        });
        assert!(!active.to_string().contains(&key));
        assert!(active["ingest"]["keyframes"].as_u64().unwrap() > 0);
        if index == 0 {
            rejected(publish(&source, &url));
        }
        finish(&mut upstream);
        for sink in &mut sinks {
            finish(sink);
        }
        let idle = wait(run, |s| {
            s["source"] == "idle" && s["recording"]["state"] == "waiting_keyframe"
        });
        assert_eq!(idle["ingest"]["connections"], index + 1);
        assert_eq!(idle["ingest"]["end"], "publisher");
        assert_eq!(idle["session_id"], session);
        assert_eq!(idle["recording"]["parts"], index + 1);
        let original = probe(&source);
        let files = movies(&dir);
        assert_eq!(files.len(), index + 1);
        let recording = verify(&original, &files[index], w, h, fps);
        let targets = [0, 1].map(|i| {
            verify(
                &original,
                &dir.join(format!("out-{index}-{i}.flv")),
                w,
                h,
                fps,
            )
        });
        report.push(json!({"width":w,"height":h,"fps":fps,"input":idle["ingest"],"targets":targets,"recording":recording}));
    }
    if emergency {
        #[cfg(any(windows, target_os = "macos"))]
        {
            crate::profile::manager::tests::emergency_controls(
                background::root().parent().unwrap(),
                &session,
                &panel.token,
                true,
            );
            // The original rejoined desk has received no local stop request.
            let run = panel.active.as_ref().unwrap();
            let until = Instant::now() + Duration::from_secs(12);
            while run.state().result.is_none() {
                assert!(Instant::now() < until);
                thread::sleep(Duration::from_millis(100));
            }
            assert_eq!(run.state().result, Some(Ok(())));
        }
    } else {
        stop(&mut panel);
    }
    assert!(TcpListener::bind(addr).is_ok());
    let profile = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(target_os = "macos") {
        "Library/Application Support/Orange Streaming/SceneStudio"
    } else {
        "Orange Streaming/SceneStudio"
    });
    let record = orange_sessions::record(&profile, 1, &session).unwrap();
    assert_eq!(record.mode, "external");
    assert_eq!(
        record
            .events
            .iter()
            .filter(|(_, _, kind, detail)| kind == "ingest_end" && detail == "上游已发送结束指令")
            .count(),
        2
    );
    assert_eq!(record.recordings.len(), 2);
    assert!(record.recordings.iter().all(|r| r.complete));
    let mut diag = vec![];
    orange_sessions::export(&profile, 1, &session, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    for secret in [&key, &panel.token, "studio-check", "127.0.0.1"] {
        assert!(!diag.contains(secret));
    }
    let proof = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"preserved_payloads":true,"rounds":report});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&proof).unwrap(),
    )
    .unwrap();
    eprintln!("{proof}");
}

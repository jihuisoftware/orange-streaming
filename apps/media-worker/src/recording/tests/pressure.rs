//! The test binary alone supplies simulated storage. Use the real programme
//! clock, both encoders, independent FFmpeg listeners and actual files.
use super::*;
use crate::{config::Config, ingest::Room, monitor};
use orange_program::recording::{Container, recovery};
use std::{
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Instant,
};
use tokio::sync::{Semaphore, watch};

struct Sink(Child);
impl Drop for Sink {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn tool(name: &str) -> Command {
    let root = std::env::var_os("FFMPEG_BIN")
        .map(PathBuf::from)
        .unwrap_or_default();
    Command::new(root.join(format!("{name}.exe")))
}
fn receive(url: &str, path: &Path) -> Sink {
    Sink(
        tool("ffmpeg")
            .args([
                "-v",
                "error",
                "-nostdin",
                "-listen",
                "1",
                "-analyzeduration",
                "200000",
                "-probesize",
                "262144",
                "-i",
                url,
                "-map",
                "0:v:0",
                "-map",
                "0:a:0",
                "-c",
                "copy",
                "-f",
                "flv",
            ])
            .arg(path)
            .stderr(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    )
}
fn decode(file: &Path) -> usize {
    check_packets(file, 0).0
}
fn check_packets(file: &Path, gaps: usize) -> (usize, Vec<usize>) {
    check_cadence(file, gaps, 25)
}
fn check_cadence(file: &Path, gaps: usize, fps: u32) -> (usize, Vec<usize>) {
    let step = 1.0 / f64::from(fps);
    let result = tool("ffmpeg")
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(file)
        .args(["-map", "0:v:0", "-map", "0:a:0", "-f", "null", "-"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{} {}",
        file.display(),
        String::from_utf8_lossy(&result.stderr)
    );
    let data = tool("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "packet=dts_time,flags",
            "-of",
            "json",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(data.status.success());
    let v = serde_json::from_slice::<Value>(&data.stdout).unwrap();
    let packets = v["packets"].as_array().unwrap();
    let time = |p: &Value| p["dts_time"].as_str().unwrap().parse::<f64>().unwrap();
    assert!(packets[0]["flags"].as_str().unwrap().contains('K'));
    let mut boundaries = Vec::new();
    for (n, pair) in packets.windows(2).enumerate() {
        let delta = time(&pair[1]) - time(&pair[0]);
        if (delta - step).abs() > 0.001 {
            assert!(
                delta > step && pair[1]["flags"].as_str().unwrap().contains('K'),
                "invalid recovery at {n} delta {delta}"
            );
            boundaries.push(n + 1);
        }
    }
    assert_eq!(
        boundaries.len(),
        gaps,
        "unexpected discontinuities {boundaries:?} in {}",
        file.display()
    );
    (packets.len(), boundaries)
}
fn check_recovered_picture(file: &Path, boundaries: &[usize]) {
    let out = tool("ffmpeg")
        .args(["-v", "error", "-xerror", "-i"])
        .arg(file)
        .args([
            "-an",
            "-vf",
            "scale=64:64:flags=neighbor",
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
    let bars = |frame: usize| {
        let pos = 3 * (4096 * frame + 23 * 64 + 12);
        let pixel = &out.stdout[pos..pos + 3];
        pixel[0] > 165 && pixel[1] > 165 && pixel[2] < 85
    };
    assert!(bars(boundaries[0] - 1));
    // The delayed colour bars must not leak into the already covered programme.
    for frame in boundaries[0]..boundaries[0] + 10 {
        assert!(!bars(frame));
    }
    assert!(bars(boundaries[1]) && bars(boundaries[2]));
}
fn check_healthy_audio(file: &Path) -> usize {
    let out = tool("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "packet=dts_time",
            "-of",
            "json",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let packets = report["packets"].as_array().unwrap();
    let at = |packet: &Value| packet["dts_time"].as_str().unwrap().parse::<f64>().unwrap();
    let first = at(&packets[0]);
    for (i, p) in packets.iter().enumerate() {
        assert!((at(p) - first - i as f64 * 1024. / 48000.).abs() < 0.0012);
    }
    packets.len()
}

async fn until(rec: &Recorder, accept: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(18);
    loop {
        let current = rec.status();
        if accept(&current) {
            return current;
        }
        assert!(Instant::now() < end, "{current}");
        tokio::time::sleep(Duration::from_millis(35)).await;
    }
}
mod inputs;
mod isolated;
struct Fixture {
    room: Arc<Room>,
    rec: Arc<Recorder>,
    journal: orange_sessions::Journal,
    id: String,
    sinks: [Sink; 2],
}

fn setup(root: &Path, db: &Path, encoder: Option<String>) -> Fixture {
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let peers = ["wide", "tall"];
    let sinks = [0, 1].map(|i| {
        receive(
            &format!("{}/check", servers[i]),
            &root.join(format!("{}.flv", peers[i])),
        )
    });
    let targets = [0, 1].map(|i| {
        orange_sessions::Target::new(peers[i].into(), "127.0.0.1".into(), &servers[i], "check")
    });
    let id = "18".repeat(16);
    let mut config:Config=serde_json::from_value(json!({
        "session":{"id":id,"room_id":1,"revision":1,"title":"录像故障测试","actor_key":"test_pattern"},
        "test_pattern":{"tone":true},"listen":"127.0.0.1:0","app":"live","stream_key":"test",
        "control_token":"ab".repeat(16),"mix":{},
        "destinations":[
        {"id":"wide","server":servers[0],"stream_key":"check","canvas":"landscape"},
        {"id":"tall","server":servers[1],"stream_key":"check","canvas":"portrait"}]
    })).unwrap();
    if let Some(id) = encoder {
        config.video.encoder = Some(id);
        config.video.resolution = orange_program::video::Resolution::P540;
    }
    config.validate().unwrap();

    let journal = orange_sessions::Journal::begin(
        db,
        config.session.as_ref().unwrap(),
        config.mode(),
        "",
        &targets,
    )
    .unwrap();
    monitor::init(
        peers.into_iter(),
        Some(id.clone()),
        Some(journal.reporter()),
        true,
    );
    let rec = Arc::new(Recorder::new(Some(journal.reporter())));
    let room = Arc::new(Room {
        live_captions: None,
        gestures: Default::default(),
        cards: None,
        end_timer: None,
        local_standby: true,
        local_reconnect: true,
        local_handoff: false,
        standby: Default::default(),
        handoff: Default::default(),
        picture_watch: Default::default(),
        mixer: crate::mixer::Mixer::new(config.mix.as_ref()).with_history(Some(journal.reporter())),
        recorder: rec.clone(),
        scenes: None,
        listen: crate::listen::Hub::new(),
        script: None,
        voice: None,
        config,
        switches: vec![Default::default(), Default::default()],
        publication: None,
        publisher: Semaphore::new(1),
    });
    Fixture {
        room,
        rec,
        journal,
        id,
        sinks,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "real Windows encoders, storage fault injection in the test binary, two local FFmpeg receivers"]
async fn live_faults_are_isolated_and_recording_can_resume() {
    let tmp = tempfile::tempdir().unwrap();
    let evidence = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").map(|base| {
        PathBuf::from(base).join(format!(
            "storage-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ))
    });
    let root = evidence.as_deref().unwrap_or(tmp.path());
    std::fs::create_dir_all(root).unwrap();
    eprintln!("Storage evidence: {}", root.display());
    let make = |name: &str, container| {
        let dir = root.join(name);
        std::fs::create_dir(&dir).unwrap();
        let mut request = spec(&dir);
        request.container = container;
        request.reserve_mib = 64;
        request
    };
    let db = tmp.path().join("history");
    let Fixture {
        room,
        rec,
        mut journal,
        id,
        mut sinks,
    } = setup(root, &db, None);
    let peers = ["wide", "tall"];
    let (stop, rx) = watch::channel(false);
    let mut slow = make("slow", Container::Mp4);
    slow.keep_recent = Some(2);
    rec.inject
        .lock()
        .unwrap()
        .stall
        .store(true, Ordering::Relaxed);
    rec.start(slow.clone()).unwrap();
    let producer = tokio::spawn(crate::native::run(room, rx));
    let pressure = until(&rec, |r| {
        r["queued_packets"].as_u64().is_some_and(|n| n >= 144)
    })
    .await;
    assert!(pressure["write_busy_ms"].as_u64().unwrap() > 1000);
    let stopped = until(&rec, |r| r["state"] == "failed").await;
    assert_eq!(stopped["fault"], "queue_packets");
    assert_eq!(stopped["peak_queued_packets"], MAX_PACKETS);
    assert_eq!(stopped["can_redirect"], true);
    assert_eq!(rec.start(slow), Err("recording busy"));
    rec.start(make("redirect", Container::Flv)).unwrap();
    assert_eq!(rec.status()["draining_run"], 1);
    until(&rec, |r| r["duration_ms"].as_u64().unwrap_or(0) >= 1300).await;
    rec.stop();
    until(&rec, |r| r["state"] == "stopped").await;
    let mut low = make("reserve", Container::Mp4);
    low.keep_recent = Some(1);
    rec.inject.lock().unwrap().low = true;
    rec.start(low).unwrap();
    let reserve = until(&rec, |r| r["can_restart"] == true).await;
    assert_eq!(reserve["fault"], "reserve");
    assert_eq!(reserve["free_bytes"], 48 * MIB);
    assert_eq!(reserve["expired"], 0);
    assert_eq!(reserve["parts"], 2);
    for (name, format) in [
        ("partial-mp4", Container::Mp4),
        ("partial-flv", Container::Flv),
    ] {
        rec.inject.lock().unwrap().partial = true;
        rec.start(make(name, format)).unwrap();
        let failed = until(&rec, |r| r["can_restart"] == true).await;
        assert_eq!(failed["fault"], "disk_full", "{failed}");
        assert_eq!(failed["state"], "failed");
        assert_eq!(failed["parts"], 2);
    }
    rec.start(make("resumed", Container::Mp4)).unwrap();
    until(&rec, |r| r["duration_ms"].as_u64().unwrap_or(0) > 3250).await;
    assert!(rec.status()["remaining_seconds"].is_u64());
    for _ in 0..3 {
        rec.pause(true).unwrap();
        rec.pause(true).unwrap();
        tokio::time::sleep(Duration::from_millis(120)).await;
        rec.pause(false).unwrap();
        let at = rec.status()["duration_ms"].as_u64().unwrap();
        until(&rec, |r| r["duration_ms"].as_u64().unwrap_or(0) > at + 550).await;
    }
    stop.send_replace(true);
    producer.await.unwrap();
    rec.finish();
    journal.close("operator_stop").unwrap();
    for sink in &mut sinks {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = sink.0.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            assert!(Instant::now() < end);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    let report = orange_sessions::record(&db, 1, &id).unwrap();
    assert_eq!(report.lost, 0);
    assert_eq!(report.recording_runs.len(), 6);
    let faults = [
        Some(Fault::QueuePackets),
        None,
        Some(Fault::Reserve),
        Some(Fault::DiskFull),
        Some(Fault::DiskFull),
        None,
    ];
    for (run, fault) in report.recording_runs.iter().zip(faults) {
        assert!(run.closed);
        assert_eq!(run.fault, fault);
        assert!(run.peak_queued_packets <= MAX_PACKETS && run.peak_queued_bytes <= MAX_BYTES);
    }
    assert!(report.recording_runs[0].max_write_ms >= 3500);
    assert!(report.outputs.iter().all(|o| {
        o.retries == 0
            && o.interruptions.is_empty()
            && o.minutes
                .iter()
                .all(|m| m.skipped_frames == 0 && m.lagged_packets == 0)
    }));
    let streams = peers.map(|name| decode(&root.join(format!("{name}.flv"))));
    assert!(streams.iter().all(|n| *n > 480));
    let mut complete = vec![];
    let mut copies = vec![];
    for part in report.recordings {
        let path = Path::new(&part.path);
        assert!(!part.expired);
        assert_eq!(path.metadata().unwrap().len(), part.bytes);
        if part.complete {
            complete.push(decode(path));
        } else {
            let before = std::fs::read(path).unwrap();
            let copy = recovery::save_copy(path, root).unwrap();
            copies.push(decode(&copy.path));
            assert_eq!(before, std::fs::read(path).unwrap());
        }
    }
    assert_eq!(copies.len(), 2);
    assert!(complete.len() >= 10);
    let mut diag = vec![];
    orange_sessions::export(&db, 1, &id, &mut diag).unwrap();
    let text = String::from_utf8(diag).unwrap();
    assert!(
        !text.contains("partial-mp4") && !text.contains("127.0.0.1") && !text.contains("Orange-")
    );
    std::fs::write(root.join("diagnostics.jsonl"), text).unwrap();
    let stats = json!({"streams":streams,"completed_frames":complete,"recovered_frames":copies,"reserve_mib":64,
        "simulated_free_mib":48,"max_write_ms":report.recording_runs[0].max_write_ms,"peak_packets":stopped["peak_queued_packets"],
        "warning_packets":pressure["queued_packets"],"warning_busy_ms":pressure["write_busy_ms"],"runs":report.recording_runs});
    std::fs::write(
        root.join("result.json"),
        serde_json::to_vec_pretty(&stats).unwrap(),
    )
    .unwrap();
    eprintln!("{stats}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated hardware MFT stall and restart with two loopback receivers"]
async fn hardware_stall_and_reopen() {
    use crate::native::hardware::INJECT;
    let tmp = tempfile::tempdir().unwrap();
    let base = PathBuf::from(std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").unwrap());
    let root = &base.join(format!(
        "encoder-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));
    std::fs::create_dir(root).unwrap();
    let db = tmp.path().join("history");
    let device = std::env::var("ORANGE_TEST_HARDWARE_ENCODER").unwrap();
    let Fixture {
        room,
        rec,
        mut journal,
        id,
        mut sinks,
    } = setup(root, &db, Some(device.clone()));
    let mut record = spec(root);
    record.container = Container::Mp4;
    record.segment_seconds = 60;
    rec.start(record).unwrap();
    let (stop, rx) = watch::channel(false);
    let producer = tokio::spawn(crate::native::run(room.clone(), rx));
    until(&rec, |s| {
        s["duration_ms"].as_u64().unwrap_or_default() > 2400
    })
    .await;
    INJECT.store(1, Ordering::SeqCst);
    until(&rec, |s| s["state"] == "waiting_keyframe").await;
    room.standby.change(0, true, || Ok(())).unwrap();
    tokio::time::sleep(Duration::from_millis(130)).await;
    assert_eq!(room.standby.snapshot()["pending"], true);
    let during = monitor::snapshot(false, None);
    assert_eq!(during["programme"]["encoder_health"][1]["recovering"], true);
    assert_eq!(during["programme"]["encoder_health"][1]["cause"], "timeout");
    until(&rec, |s| s["parts"] == 2 && s["state"] == "recording").await;
    assert_eq!(room.standby.snapshot()["pending"], false);
    tokio::time::sleep(Duration::from_millis(900)).await;
    room.standby.change(1, false, || Ok(())).unwrap();
    tokio::time::sleep(Duration::from_millis(1300)).await;
    INJECT.store(2, Ordering::SeqCst);
    until(&rec, |s| s["parts"] == 3 && s["state"] == "recording").await;
    tokio::time::sleep(Duration::from_millis(1400)).await;
    rec.stop();
    until(&rec, |s| s["state"] == "stopped").await;
    let mut record = spec(root);
    record.canvas = Some(Canvas::Landscape);
    record.container = Container::Mp4;
    record.segment_seconds = 60;
    rec.start(record).unwrap();
    until(&rec, |s| s["duration_ms"].as_u64().unwrap_or(0) > 1100).await;
    INJECT.store(1, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(rec.status()["parts"], 1);
    let status = monitor::snapshot(false, None);
    let health = status["programme"]["encoder_health"].as_array().unwrap();
    assert_eq!(health.len(), 2);
    assert_eq!(health[0]["gaps"], 0);
    assert_eq!(health[1]["gaps"], 3);
    assert_eq!(health[1]["recovering"], false);
    let skipped = health[1]["skipped"].as_u64().unwrap();
    assert!((22..90).contains(&skipped));
    stop.send_replace(true);
    producer.await.unwrap();
    rec.finish();
    journal.close("operator_stop").unwrap();
    for sink in &mut sinks {
        let end = Instant::now() + Duration::from_secs(10);
        while sink.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(sink.0.wait().unwrap().success());
    }
    let report = orange_sessions::record(&db, 1, &id).unwrap();
    assert_eq!(report.lost, 0);
    assert_eq!(report.outputs.len(), 2);
    for output in &report.outputs {
        assert_eq!(output.retries, 0);
        let dropped = output.minutes.iter().map(|m| m.skipped_frames).sum::<u64>();
        assert_eq!(dropped, if output.id == "tall" { skipped } else { 0 });
    }
    let mut diag = vec![];
    orange_sessions::export(&db, 1, &id, &mut diag).unwrap();
    let text = String::from_utf8(diag).unwrap();
    assert_eq!(text.matches("关键帧恢复").count(), 3);
    assert_eq!(text.matches("等待编码超时").count(), 2);
    assert_eq!(text.matches("重新打开编码器").count(), 1);
    assert!(!text.contains(&device) && !text.contains("test device removed"));
    let wide = decode(&root.join("wide.flv"));
    let audio = check_healthy_audio(&root.join("wide.flv"));
    let (tall, boundaries) = check_packets(&root.join("tall.flv"), 3);
    check_recovered_picture(&root.join("tall.flv"), &boundaries);
    let mut parts = vec![];
    for part in report.recordings {
        assert!(part.complete);
        parts.push(decode(Path::new(&part.path)));
    }
    assert_eq!(parts.len(), 4);
    assert!(wide > 145 && tall > 120);
    let result = json!({"wide":wide,"healthy_audio":audio,"tall":tall,"boundaries":boundaries,"parts":parts,"health":health});
    std::fs::write(
        root.join("result.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
    std::fs::write(root.join("diagnostics.jsonl"), text).unwrap();
    eprintln!("{result}");
}

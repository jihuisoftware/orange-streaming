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
    assert!(
        packets
            .windows(2)
            .all(|w| (time(&w[1]) - time(&w[0]) - 0.04).abs() < 0.001)
    );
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
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let peers = ["wide", "tall"];
    let mut sinks = [0, 1].map(|i| {
        receive(
            &format!("{}/check", servers[i]),
            &root.join(format!("{}.flv", peers[i])),
        )
    });
    let targets = [0, 1].map(|i| {
        orange_sessions::Target::new(peers[i].into(), "127.0.0.1".into(), &servers[i], "check")
    });
    let id = "18".repeat(16);
    let config:Config=serde_json::from_value(json!({
        "session":{"id":id,"room_id":1,"revision":1,"title":"录像故障测试","actor_key":"test_pattern"},
        "test_pattern":{"tone":true},"listen":"127.0.0.1:0","app":"live","stream_key":"test",
        "control_token":"ab".repeat(16),"mix":{},
        "destinations":[
        {"id":"wide","server":servers[0],"stream_key":"check","canvas":"landscape"},
        {"id":"tall","server":servers[1],"stream_key":"check","canvas":"portrait"}]
    })).unwrap();
    config.validate().unwrap();
    let db = tmp.path().join("history");
    let mut journal = orange_sessions::Journal::begin(
        &db,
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
    );
    let rec = Arc::new(Recorder::new(Some(journal.reporter())));
    let room = Arc::new(Room {
        local_standby: true,
        local_handoff: false,
        standby: Default::default(),
        handoff: Default::default(),
        mixer: crate::mixer::Mixer::new(config.mix.as_ref()),
        recorder: rec.clone(),
        scenes: None,
        listen: crate::listen::Hub::new(),
        script: None,
        voice: None,
        config,
        switches: vec![watch::channel(true).0, watch::channel(true).0],
        publisher: Semaphore::new(1),
    });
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

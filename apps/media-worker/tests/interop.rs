//! Run with FFMPEG_BIN pointing at a directory containing ffmpeg and ffprobe.
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn tool(name: &str) -> Command {
    let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("FFMPEG_BIN")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(name);
    Command::new(path)
}

fn receiver(url: &str, dir: &Path, name: &str) -> Process {
    Process(
        tool("ffmpeg")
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
                url,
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
            ])
            .arg(dir.join(format!("{name}.flv")))
            .stderr(File::create(dir.join(format!("{name}.log"))).unwrap())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    )
}

fn wait_event(rx: &mpsc::Receiver<Value>, pred: impl Fn(&Value) -> bool, limit: Duration) -> Value {
    let end = Instant::now() + limit;
    loop {
        let event = rx
            .recv_timeout(end.saturating_duration_since(Instant::now()))
            .expect("worker event timed out");
        if pred(&event) {
            return event;
        }
    }
}

fn packets(file: &Path, track: &str) -> Vec<Value> {
    let out = tool("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            track,
            "-show_packets",
            "-show_entries",
            "packet=dts_time,flags,data_hash",
            "-show_data_hash",
            "SHA256",
            "-of",
            "json",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice::<Value>(&out.stdout).unwrap()["packets"]
        .as_array()
        .unwrap()
        .clone()
}

fn seconds(packet: &Value) -> f64 {
    packet["dts_time"].as_str().unwrap().parse().unwrap()
}

const CONTROL_KEY: &str = "test-only-controller-1234567890123456789";

fn admin(addr: &str, mut cmd: Value) -> Value {
    cmd["token"] = CONTROL_KEY.into();
    let mut conn = TcpStream::connect(addr).unwrap();
    conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    writeln!(conn, "{cmd}").unwrap();
    let mut line = String::new();
    BufReader::new(conn).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

#[test]
#[ignore = "independent FFmpeg network interop and 60-second outage"]
fn healthy_destination_is_continuous_and_failed_destination_resumes() {
    let dir = std::env::temp_dir().join(format!(
        "orange-relay-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));
    std::fs::create_dir(&dir).unwrap();
    eprintln!("Capture evidence: {}", dir.display());
    let ports: Vec<_> = (0..2)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let servers: Vec<_> = ports
        .iter()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()))
        .collect();
    drop(ports);
    let mut a = receiver(&format!("{}/one", servers[0]), &dir, "healthy");
    let b = receiver(&format!("{}/two", servers[1]), &dir, "before");
    let mut worker = Process(
        Command::new(env!("CARGO_BIN_EXE_orange-media-worker"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let config = json!({"listen":"127.0.0.1:0","app":"live","stream_key":"test","control_token":CONTROL_KEY,
        "destinations":[{"id":"a","server":servers[0],"stream_key":"one"},{"id":"b","server":servers[1],"stream_key":"two"}]});
    writeln!(worker.0.stdin.as_mut().unwrap(), "{config}").unwrap();
    let stdout = worker.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let mut log = File::create(dir.join("worker.ndjson")).unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            writeln!(log, "{line}").unwrap();
            if let Ok(event) = serde_json::from_str(&line) {
                let _ = tx.send(event);
            }
        }
    });
    let listening = wait_event(&rx, |e| e["listening"].is_string(), Duration::from_secs(5));
    let ingest = format!(
        "rtmp://{}/live/test",
        listening["listening"].as_str().unwrap()
    );
    let admin_addr = listening["control"].as_str().unwrap();
    let mut source = Process(
        tool("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "warning",
                "-re",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=25",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=997:sample_rate=48000",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-tune",
                "zerolatency",
                "-g",
                "25",
                "-keyint_min",
                "25",
                "-sc_threshold",
                "0",
                "-c:a",
                "aac",
                "-b:a",
                "96k",
                "-f",
                "flv",
                &ingest,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(File::create(dir.join("source.log")).unwrap())
            .spawn()
            .unwrap(),
    );
    let sending = |e: &Value, id: &str| e["destination"] == id && e["state"] == "sending";
    let mut active = HashSet::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    while active.len() < 2 {
        let e = wait_event(
            &rx,
            |e| sending(e, "a") || sending(e, "b"),
            deadline.saturating_duration_since(Instant::now()),
        );
        active.insert(e["destination"].as_str().unwrap().to_owned());
    }
    std::thread::sleep(Duration::from_secs(3));
    drop(worker.0.stdin.take());
    let snapshot = admin(admin_addr, json!({"command":"snapshot"}));
    assert_eq!(snapshot["source"], "publishing");
    assert_eq!(snapshot["destinations"].as_array().unwrap().len(), 2);
    drop(b);
    wait_event(
        &rx,
        |e| e["destination"] == "b" && e["state"] == "retrying",
        Duration::from_secs(8),
    );
    std::thread::sleep(Duration::from_secs(60));
    let recovery = Instant::now();
    let mut b2 = receiver(&format!("{}/two", servers[1]), &dir, "recovered");
    wait_event(&rx, |e| sending(e, "b"), Duration::from_secs(30));
    let recovered_in = recovery.elapsed();
    std::thread::sleep(Duration::from_secs(3));
    let stopped = admin(
        admin_addr,
        json!({"command":"set_enabled","id":"b","enabled":false}),
    );
    assert_eq!(stopped["enabled"], false);
    wait_event(
        &rx,
        |e| e["state"] == "stopped" && e["destination"] == "b",
        Duration::from_secs(3),
    );
    let mut b3 = receiver(&format!("{}/two", servers[1]), &dir, "resumed");
    admin(
        admin_addr,
        json!({"command":"set_enabled","id":"b","enabled":true}),
    );
    wait_event(&rx, |e| sending(e, "b"), Duration::from_secs(10));
    std::thread::sleep(Duration::from_secs(3));
    source.0.stdin.as_mut().unwrap().write_all(b"q\n").unwrap();
    let end = Instant::now() + Duration::from_secs(6);
    while source.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < end, "source did not exit");
        std::thread::sleep(Duration::from_millis(50));
    }
    let end = Instant::now() + Duration::from_secs(8);
    for receiver in [&mut a, &mut b2, &mut b3] {
        while receiver.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end, "receiver did not finish");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    for capture in ["healthy", "before", "recovered", "resumed"] {
        let out = tool("ffmpeg")
            .args(["-nostdin", "-v", "error", "-xerror", "-i"])
            .arg(dir.join(format!("{capture}.flv")))
            .args(["-f", "null", "-"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{capture}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    for (track, limit) in [("v:0", 0.041), ("a:0", 0.023)] {
        let main = packets(&dir.join("healthy.flv"), track);
        let span = seconds(main.last().unwrap()) - seconds(&main[0]);
        assert!(span > 65.0);
        let gaps = main.windows(2).map(|p| seconds(&p[1]) - seconds(&p[0]));
        let mut max_gap = f64::default();
        for gap in gaps {
            assert!(gap > 0.0 && gap < limit, "{track} gap {gap}");
            max_gap = max_gap.max(gap);
        }
        let hashes: HashSet<_> = main
            .iter()
            .map(|p| p["data_hash"].as_str().unwrap())
            .collect();
        let recovered = packets(&dir.join("recovered.flv"), track);
        assert!(recovered.len() > 45 && seconds(&recovered[0]) < 0.1);
        assert!(
            recovered
                .iter()
                .all(|p| hashes.contains(p["data_hash"].as_str().unwrap()))
        );
        if track == "v:0" {
            assert!(recovered[0]["flags"].as_str().unwrap().contains('K'));
        }
        eprintln!(
            "{track}: {} healthy packets, span={span:.3}s max_gap={max_gap:.3}s, {} matching recovered packets, reconnect={recovered_in:?}",
            main.len(),
            recovered.len()
        );
    }
}

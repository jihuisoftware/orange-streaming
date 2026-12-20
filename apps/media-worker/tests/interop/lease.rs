//! Keep the control pipe open, deliver one renewal, then deliberately
//! withhold further grants. Only test-pattern video reaches the local sink.
use super::*;
#[test]
#[ignore = "live supervised worker with a controlled FFmpeg receiver"]
fn publisher_stops_on_expiry_even_with_open_supervisor_pipe() {
    let exe = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut sink = receiver(
        &format!("rtmp://{addr}/live/lease-test"),
        dir.path(),
        "watchdog",
    );
    let mut worker = Process(
        Command::new(exe)
            .arg("--supervised")
            .env("LOCALAPPDATA", dir.path())
            .env("HOME", dir.path())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .stdin(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let now = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
    };
    let start = now();
    let payload = json!({"lease_protocol":1,"lease_until_ms":start+4200,
        "config":{"listen":"127.0.0.1:0","app":"live","stream_key":"fixture","test_pattern":{"tone":true},
        "destinations":[{"id":"local","server":format!("rtmp://{addr}/live"),"stream_key":"lease-test"}]}});
    writeln!(worker.0.stdin.as_mut().unwrap(), "{payload}").unwrap();
    std::thread::sleep(Duration::from_secs(2));
    let until = now() + 4200;
    for stamp in [until, until - 1400, until + 30000] {
        writeln!(
            worker.0.stdin.as_mut().unwrap(),
            "{}",
            json!({"lease_until_ms":stamp})
        )
        .unwrap();
    }
    let status = loop {
        if let Some(status) = worker.0.try_wait().unwrap() {
            break status;
        }
        assert!(now() < until + 1700, "expired worker still alive");
        std::thread::sleep(Duration::from_millis(25));
    };
    assert_eq!(status.code(), Some(75));
    let stopped = now();
    assert!(stopped >= until);
    while sink.0.try_wait().unwrap().is_none() {
        assert!(now() < until + 5000, "old connection did not close");
        std::thread::sleep(Duration::from_millis(20));
    }
    let path = dir.path().join("watchdog.flv");
    let video = packets(&path, "v");
    assert!(video.len() > 100);
    assert!(
        video
            .windows(2)
            .all(|p| (seconds(&p[1]) - seconds(&p[0]) - 0.04).abs() < 0.001)
    );
    let data = decode(
        &path,
        &[
            "-an",
            "-vf",
            "scale=16:16",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
        ],
    );
    assert_eq!(data.len(), video.len() * 768);
    let pcm = decode(&path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    assert!(
        pcm.as_chunks::<2>()
            .0
            .iter()
            .any(|b| i16::from_le_bytes(*b).unsigned_abs() > 1000)
    );
    eprintln!(
        "Worker exited {} ms after lease deadline, {} continuous frames and {} audio samples",
        stopped - until,
        video.len(),
        pcm.len() / 2
    );
}

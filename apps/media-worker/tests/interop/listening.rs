use super::*;
use orange_program::monitor_feed::{Block, RATE, VERSION};

pub(super) fn subscribe(addr: &str, key: &str, session: &str) -> (Value, BufReader<TcpStream>) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    writeln!(
        s,
        "{}",
        json!({"command":"monitor_feed","token":key,"session_id":session,"canvas":"landscape"})
    )
    .unwrap();
    let mut reader = BufReader::new(s);
    let mut line = String::new();
    let _ = reader.read_line(&mut line);
    (serde_json::from_str(&line).unwrap_or(Value::Null), reader)
}
#[test]
#[ignore = "requires Windows audio endpoint, native desktop test binary and isolated RTMP receivers"]
fn local_monitor_is_independent_of_broadcast_audio() {
    let desktop = std::env::var_os("ORANGE_TEST_DESKTOP_MONITOR").unwrap();
    let exe = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER").unwrap();
    let dir =
        PathBuf::from(std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").unwrap()).join(format!(
            "local-monitor-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
    std::fs::create_dir_all(&dir).unwrap();
    eprintln!("Audio monitor evidence: {}", dir.display());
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
        .map(|(i, s)| receiver(&format!("{s}/check"), &dir, &format!("out-{i}")))
        .collect();
    let mut worker = Process(
        Command::new(exe)
            .env("LOCALAPPDATA", dir.join("worker"))
            .env("HOME", dir.join("worker"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let id = "fedcba9876543210fedcba9876543210";
    let cfg = json!({"listen":"127.0.0.1:0","app":"live","stream_key":"test","control_token":CONTROL_KEY,
        "session":{"id":id,"room_id":1,"revision":1,"title":"音频监听验收","actor_key":"orange-duck"},
        "native":{"asset":{"source":"builtin","id":"orange-duck"}},
        "destinations":servers.iter().enumerate().map(|(i,s)|json!({"id":format!("out{i}"),"server":s,
            "canvas":if i==0{"landscape"}else{"portrait"},"stream_key":"check"})).collect::<Vec<_>>()});
    writeln!(worker.0.stdin.take().unwrap(), "{cfg}").unwrap();
    let stdout = worker.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                let _ = tx.send(v);
            }
        }
    });
    let hello = wait_event(&rx, |v| v["control"].is_string(), Duration::from_secs(10));
    let addr = hello["control"].as_str().unwrap();
    let mut connected = HashSet::new();
    while connected.len() < 2 {
        let d = wait_event(&rx, |v| v["state"] == "sending", Duration::from_secs(15));
        connected.insert(d["destination"].as_str().unwrap().to_owned());
    }
    assert!(subscribe(addr, "invalid", id).0.is_null());
    assert_eq!(
        subscribe(addr, CONTROL_KEY, "old").0["error"],
        "stale session"
    );
    {
        let (h, mut one) = subscribe(addr, CONTROL_KEY, id);
        assert_eq!(h["monitor"], VERSION);
        assert_eq!(h["rate"], RATE);
        let (_h, two) = subscribe(addr, CONTROL_KEY, id);
        assert_eq!(subscribe(addr, CONTROL_KEY, id).0["error"], "monitor busy");
        let a = Block::read(&mut one).unwrap();
        let b = Block::read(&mut one).unwrap();
        assert_eq!(b.sample - a.sample, 1920);
        drop(two);
    }
    std::thread::sleep(Duration::from_millis(180));
    let run = Command::new(desktop)
        .args([
            "native_local_monitor_follows_device_clock",
            "--ignored",
            "--nocapture",
        ])
        .env("ORANGE_TEST_LISTEN_DIR", &dir)
        .env("ORANGE_TEST_LISTEN_ADDR", addr)
        .env("ORANGE_TEST_LISTEN_TOKEN", CONTROL_KEY)
        .env("ORANGE_TEST_LISTEN_SESSION", id)
        .env("LOCALAPPDATA", dir.join("desk"))
        .env("HOME", dir.join("desk"))
        .output()
        .unwrap();
    std::fs::write(
        dir.join("desktop-test.log"),
        [run.stdout.as_slice(), run.stderr.as_slice()].concat(),
    )
    .unwrap();
    assert!(
        run.status.success(),
        "desktop monitor failed: {}\n{}",
        run.status,
        String::from_utf8_lossy(&run.stderr)
    );
    let desk: Value =
        serde_json::from_slice(&std::fs::read(dir.join("desktop-monitor.json")).unwrap()).unwrap();
    let snapshot = admin(addr, json!({"command":"snapshot"}));
    assert_eq!(
        admin(addr, json!({"command":"shutdown","session_id":id}))["stopping"],
        true
    );
    assert!(worker.0.wait().unwrap().success());
    let mut evidence = vec![];
    for (i, sink) in sinks.iter_mut().enumerate() {
        assert!(sink.0.wait().unwrap().success());
        let file = dir.join(format!("out-{i}.flv"));
        let raw = decode(
            &file,
            &["-map", "0:a:0", "-f", "s16le", "-ac", "1", "-ar", "48000"],
        );
        let pcm = raw.as_chunks::<2>().0;
        let origin = snapshot["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["destination"] == format!("out{i}"))
            .unwrap()["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48;
        let rms = |phase: &Value| {
            let a = (phase["start"].as_u64().unwrap() - origin) as usize;
            let len = phase["samples"].as_u64().unwrap() as usize;
            let samples = &pcm[a..a + len];
            assert!(
                samples
                    .iter()
                    .filter(|x| i16::from_le_bytes(**x).unsigned_abs() > 600)
                    .count()
                    > 3000
            );
            (samples
                .iter()
                .map(|x| (f64::from(i16::from_le_bytes(*x)) / 32768.).powi(2))
                .sum::<f64>()
                / len as f64)
                .sqrt()
        };
        let muted = rms(&desk["muted"]);
        let on = rms(&desk["audible"]);
        let quieter = rms(&desk["quieter"]);
        assert!(
            (quieter / on - 1.).abs() < 0.05,
            "monitor gain changed programme RMS: {quieter}/{on}"
        );
        assert!(
            (muted / on - 1.).abs() < 0.05,
            "listener gain altered output {i}: {muted} / {on}"
        );
        let pts = packets(&file, "v:0");
        assert!(
            pts.windows(2)
                .all(|p| (seconds(&p[1]) - seconds(&p[0]) - 0.04).abs() < 0.001)
        );
        evidence.push(json!({"capture":format!("out-{i}.flv"),"frames":pts.len(),"origin_ms":origin/48,"rms_with_muted_listener":muted,"rms_with_enabled_listener":on,"rms_with_quieter_listener":quieter}));
    }
    std::fs::write(
        dir.join("receiver-audio.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
}

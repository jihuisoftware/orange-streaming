use super::*;
use std::io;

struct Live {
    process: Process,
    admin: String,
    token: String,
    id: String,
}
impl Live {
    fn call(&self, mut command: Value) -> Value {
        command["token"] = self.token.clone().into();
        if command.get("session_id").is_none() {
            command["session_id"] = self.id.clone().into();
        }
        call(&self.admin, &command).unwrap()
    }
    fn stop(&mut self) {
        assert_eq!(self.call(json!({"command":"shutdown"}))["stopping"], true);
        let until = Instant::now() + Duration::from_secs(8);
        while self.process.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn wait_sending(&self) {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            let s = self.call(json!({"command":"snapshot"}));
            assert_eq!(s["session_id"], self.id);
            assert_ne!(s["source"], "failed", "{s}");
            if s["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .all(|o| o["state"] == "sending" && o["media_bytes"].as_u64().unwrap_or(0) > 0)
            {
                return;
            }
            assert!(Instant::now() < until, "outputs not sending: {s}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
fn call(addr: &str, cmd: &Value) -> io::Result<Value> {
    let mut stream = TcpStream::connect(addr)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    writeln!(stream, "{cmd}")?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    serde_json::from_str(&line).map_err(io::Error::other)
}
fn start(dir: &Path, room: u32, run: u32, actor: &str, servers: &[String]) -> io::Result<Live> {
    let id = format!("{run:032x}");
    let token = format!("control-for-room-{room:024}");
    let inputs:Vec<_>=servers.iter().enumerate().map(|(i,server)|json!({"id":format!("out-{i}"),"server":server,"stream_key":"secret-test-key"})).collect();
    let cfg = json!({"session":{"id":id,"room_id":room,"revision":7,"title":format!("测试房间 {room}"),"actor_key":actor},
        "control_token":token,"listen":"127.0.0.1:0","app":"live","stream_key":"private-input-canary",
        "destinations":inputs,"native":{"asset":{"source":"builtin","id":actor},"name":actor}});
    let mut process = Process(
        Command::new(std::env::var_os("ORANGE_TEST_PROGRAM_WORKER").unwrap())
            .env("LOCALAPPDATA", dir)
            .env("HOME", dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(File::create(dir.join(format!("{run}.log")))?)
            .spawn()?,
    );
    writeln!(process.0.stdin.take().unwrap(), "{cfg}")?;
    let stdout = process.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(e) = serde_json::from_str::<Value>(&line)
                && let Some(addr) = e["control"].as_str()
            {
                let _ = tx.send(addr.to_owned());
                break;
            }
        }
    });
    let addr = rx
        .recv_timeout(Duration::from_secs(8))
        .map_err(io::Error::other)?;
    Ok(Live {
        process,
        admin: addr,
        token,
        id,
    })
}
fn wait_receiver(process: &mut Process) {
    let until = Instant::now() + Duration::from_secs(8);
    while process.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore = "two simultaneous release native media workers, four independent FFmpeg receivers"]
fn two_rooms_keep_independent_histories_and_recover_a_crashed_owner() {
    let dir = std::env::temp_dir().join(format!(
        "orange-rooms-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));
    std::fs::create_dir(&dir).unwrap();
    let data = dir.join(crate::WORKER_PROFILE);
    eprintln!("Concurrent room evidence: {}", dir.display());
    let ports: Vec<_> = (0..4)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let servers: Vec<_> = ports
        .iter()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()))
        .collect();
    drop(ports);
    let mut sinks: Vec<_> = servers
        .iter()
        .enumerate()
        .map(|(i, url)| {
            receiver(
                &format!("{url}/secret-test-key"),
                &dir,
                &format!("capture-{i}"),
            )
        })
        .collect();
    let mut a = start(&dir, 1, 1, "orange-duck", &servers[..2]).unwrap();
    let mut b = start(&dir, 2, 2, "copper-fox", &servers[2..]).unwrap();
    a.wait_sending();
    b.wait_sending();
    // Different room credentials and stale session commands must not affect the running room.
    assert!(
        call(
            &b.admin,
            &json!({"command":"shutdown","session_id":b.id,"token":a.token})
        )
        .is_err()
    );
    assert_eq!(
        b.call(json!({"command":"shutdown","session_id":a.id}))["error"],
        "stale session"
    );
    assert!(start(&dir, 3, 3, "orange-duck", &servers[0..1]).is_err());
    assert!(orange_sessions::sessions(&data, 3).unwrap().is_empty());
    assert!(
        orange_sessions::sessions(&data, 1).unwrap()[0]
            .end
            .is_none()
    );
    assert!(
        orange_sessions::sessions(&data, 2).unwrap()[0]
            .end
            .is_none()
    );
    std::thread::sleep(Duration::from_secs(3));
    let before = b.call(json!({"command":"snapshot"}))["destinations"][0]["media_bytes"]
        .as_u64()
        .unwrap();
    a.process.0.kill().unwrap();
    a.process.0.wait().unwrap();
    let rows = orange_sessions::sessions(&data, 1).unwrap();
    assert_eq!(rows[0].reason, "worker_lost");
    assert!(orange_sessions::record(&data, 2, &a.id).is_err());
    for i in 0..2 {
        wait_receiver(&mut sinks[i]);
        sinks[i] = receiver(
            &format!("{}/secret-test-key", servers[i]),
            &dir,
            &format!("restart-{i}"),
        );
    }
    let mut replacement = start(&dir, 1, 4, "orange-duck", &servers[..2]).unwrap();
    replacement.wait_sending();
    assert_eq!(
        replacement.call(json!({"command":"shutdown","session_id":a.id}))["error"],
        "stale session"
    );
    std::thread::sleep(Duration::from_secs(3));
    let after = b.call(json!({"command":"snapshot"}))["destinations"][0]["media_bytes"]
        .as_u64()
        .unwrap();
    assert!(after > before);
    replacement.stop();
    b.stop();
    for sink in &mut sinks {
        wait_receiver(sink);
    }
    assert_eq!(orange_sessions::sessions(&data, 1).unwrap().len(), 2);
    for (room, session, actor) in [
        (1, &replacement.id, "orange-duck"),
        (2, &b.id, "copper-fox"),
    ] {
        let r = orange_sessions::record(&data, room, session).unwrap();
        assert_eq!(r.actor, actor);
        assert_eq!(r.revision, 7);
        assert_eq!(r.lost, 0);
        assert_eq!(r.outputs.len(), 2);
        for o in &r.outputs {
            assert!(o.bytes > 1000 && o.sending_ms > 1000);
            assert_eq!(o.host, "127.0.0.1");
        }
        assert!(
            r.events
                .iter()
                .any(|e| e.2 == "ended" && e.3 == "operator_stop")
        );
    }
    for name in [
        "capture-0",
        "capture-1",
        "capture-2",
        "capture-3",
        "restart-0",
        "restart-1",
    ] {
        let path = dir.join(format!("{name}.flv"));
        let bytes = decode(
            &path,
            &[
                "-map",
                "0:v:0",
                "-frames:v",
                "1",
                "-vf",
                "scale=160:90",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
            ],
        );
        assert_eq!(bytes.len(), 160 * 90 * 3);
        assert!(!packets(&path, "a:0").is_empty());
    }
    let video = packets(&dir.join("capture-2.flv"), "v:0");
    assert!(video.windows(2).all(|p| {
        let gap = seconds(&p[1]) - seconds(&p[0]);
        gap > 0. && gap < 0.041
    }));
    let db = std::fs::read(data.join("studio.sqlite3")).unwrap();
    for secret in ["secret-test-key", "private-input-canary", &b.token] {
        assert!(
            !db.windows(secret.len()).any(|s| s == secret.as_bytes()),
            "credential persisted in journal"
        );
    }
    eprintln!(
        "Two rooms, four outputs, six decodable captures; room B remained continuous over {} video packets; room A recovered after forced worker exit.",
        video.len()
    );
}

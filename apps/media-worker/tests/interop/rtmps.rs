use super::*;
use std::sync::{Arc, atomic::Ordering};
#[path = "../../../../tools/test-support/rtmps.rs"]
mod gateway;
use gateway::{Listener, authority, identity};
fn done(p: &mut Process) {
    let end = Instant::now() + Duration::from_secs(8);
    while p.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < end, "stream did not close");
        std::thread::sleep(Duration::from_millis(50));
    }
}
fn anchor(server: &str, ca: &Path) -> orange_credentials::rtmps::TrustAnchor {
    orange_credentials::rtmps::TrustAnchor::import(&url::Url::parse(server).unwrap(), ca).unwrap()
}
#[test]
#[ignore = "ephemeral certificates, real TLS connections, native Mandarin programme and independent FFmpeg receivers"]
fn scoped_tls_rejects_untrusted_peers_and_recovers_on_a_keyframe() {
    let private = tempfile::tempdir().unwrap();
    let keys = private.path();
    authority(keys, "root-a");
    authority(keys, "root-b");
    let certs = Arc::new([
        identity(keys, "valid", "localhost", "root-a", "11"),
        identity(keys, "wrong-name", "wrong.test", "root-a", "12"),
        identity(keys, "wrong-root", "localhost", "root-b", "13"),
    ]);
    let ca = keys.join("root-a.pem");
    let root = std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = root.join(format!(
        "rtmps-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    eprintln!("RTMPS captures: {}", dir.display());
    let ports: Vec<_> = (0..4)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let sockets: Vec<_> = ports.iter().map(|p| p.local_addr().unwrap()).collect();
    drop(ports);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let healthy = rt.block_on(Listener::open(&certs, sockets[0]));
    let changing = rt.block_on(Listener::open(&certs, sockets[1]));
    let system = rt.block_on(Listener::open(&certs, sockets[3]));
    let backend = |idx: usize| format!("rtmp://{}/live", sockets[idx]);
    let mut good = receiver(&format!("{}/check", backend(0)), &dir, "secure");
    let mut before = receiver(&format!("{}/check", backend(1)), &dir, "before");
    let mut plain = receiver(&format!("{}/check", backend(2)), &dir, "reference");
    let session = "831ABCDEF0123456789ABCDEF0123456";
    let isolated = tempfile::tempdir().unwrap();
    let mut worker = Process(
        Command::new(std::env::var_os("ORANGE_TEST_PROGRAM_WORKER").expect("release media worker"))
            .env("LOCALAPPDATA", isolated.path())
            .env("HOME", isolated.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let anchor_a = anchor(&healthy.server, &ca);
    let url = url::Url::parse(&healthy.server).unwrap();
    let der = tokio_native_tls::native_tls::Certificate::from_pem(&std::fs::read(&ca).unwrap())
        .unwrap()
        .to_der()
        .unwrap();
    let binary = keys.join("public.der");
    std::fs::write(&binary, &der).unwrap();
    assert_eq!(anchor(&healthy.server, &binary), anchor_a);
    let mut trailing = der;
    trailing.push(0);
    std::fs::write(&binary, trailing).unwrap();
    assert!(orange_credentials::rtmps::TrustAnchor::import(&url, &binary).is_err());
    assert!(
        orange_credentials::rtmps::TrustAnchor::import(&url, &keys.join("root-a.key")).is_err()
    );
    assert!(
        anchor_a
            .validate(&url::Url::parse(&backend(0)).unwrap())
            .is_err()
    );
    assert!(
        anchor_a
            .validate(&url::Url::parse(&changing.server).unwrap())
            .is_err()
    );
    let cfg = json!({"listen":"127.0.0.1:0","app":"live","stream_key":"source","control_token":CONTROL_KEY,
        "session":{"id":session,"room_id":1,"revision":1,"title":"受控 RTMPS 验收","actor_key":"orange-duck"},
        "native":{"asset":{"source":"builtin","id":"orange-duck"},"name":"安全传输试播"},
        "destinations":[{"id":"good","server":healthy.server,"stream_key":"check","trust_anchor":anchor_a},
          {"id":"changing","server":changing.server,"stream_key":"check","trust_anchor":anchor(&changing.server,&ca)},
          {"id":"plain","server":backend(2),"stream_key":"check"},
          {"id":"shared_system","server":healthy.server,"stream_key":"another-private-stream"},
          {"id":"system","server":system.server,"stream_key":"must-stay-private"}]});
    writeln!(worker.0.stdin.take().unwrap(), "{cfg}").unwrap();
    let (tx, rx) = mpsc::channel();
    let mut log = File::create(dir.join("events.ndjson")).unwrap();
    let stdout = worker.0.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            writeln!(log, "{line}").unwrap();
            if let Ok(e) = serde_json::from_str::<Value>(&line) {
                let _ = tx.send(e);
            }
        }
    });
    let hello = wait_event(&rx, |e| e["control"].is_string(), Duration::from_secs(10));
    let addr = hello["control"].as_str().unwrap();
    let send = |mut cmd: Value| {
        cmd["session_id"] = session.into();
        admin(addr, cmd)
    };
    let endpoint = |id: &str| {
        let snap = send(json!({"command":"snapshot"}));
        snap["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["destination"] == id)
            .unwrap()
            .clone()
    };
    let until = Instant::now() + Duration::from_secs(25);
    let mut rejected_defaults = HashSet::new();
    loop {
        let s = admin(addr, json!({"command":"snapshot"}));
        let out = s["destinations"].as_array().unwrap();
        for d in out {
            if matches!(d["destination"].as_str(), Some("system" | "shared_system"))
                && d["error_kind"] == "tls_handshake"
            {
                rejected_defaults.insert(d["destination"].as_str().unwrap().to_owned());
            }
        }
        if out.iter().filter(|d| d["state"] == "sending").count() == 3
            && rejected_defaults.len() == 2
        {
            break;
        }
        assert!(
            Instant::now() < until,
            "initial output states: {}",
            s["destinations"]
        );
        std::thread::sleep(Duration::from_millis(150));
    }
    let say = |key: &str| {
        let reply = send(
            json!({"command":"speak","request_id":key,"text":"橘子直播间正在验证加密节目传输。"}),
        );
        assert!(reply["generation"].is_u64(), "{reply}");
    };
    say("before-rotation");
    std::thread::sleep(Duration::from_secs(4));
    // Preserve a stable copy of the already-received packets as the observation evidence.
    let proof = dir.join("observed.flv");
    assert!(
        tool("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(dir.join("before.flv"))
            .args(["-map", "0:v:0", "-map", "0:a:0", "-c", "copy", "-f", "flv"])
            .arg(&proof)
            .status()
            .unwrap()
            .success()
    );
    decode(&proof, &["-map", "0:v:0", "-f", "null"]);
    let sound = decode(&proof, &["-map", "0:a:0", "-f", "s16le"]);
    assert!(
        sound
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|v| i16::from_le_bytes(**v).unsigned_abs() > 600)
            .count()
            > 1000
    );
    use sha2::{Digest, Sha256};
    let digest = format!("{:x}", Sha256::digest(std::fs::read(&proof).unwrap()));
    let checked = json!({"command":"viewer_check","check":{"request_id":format!("{:032x}",11),"destination":"changing",
        "connection":endpoint("changing")["connection"],"receiver":"controlled_receiver","picture":true,"sound":true,"evidence_sha256":digest}});
    let saved = send(checked.clone());
    assert_eq!(saved["observation"]["check"]["evidence_sha256"], digest);
    assert_eq!(send(checked.clone()), saved);
    assert_eq!(endpoint("changing")["viewing"][0], saved["observation"]);
    changing.mode.send_replace(1);
    done(&mut before);
    let rejected = |mode: usize| {
        let end = Instant::now() + Duration::from_secs(15);
        while changing.attempts[mode].load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(100));
        }
        let snap = admin(addr, json!({"command":"snapshot"}));
        let out = &snap["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["destination"] == "changing")
            .unwrap();
        assert!(
            out["error_kind"] == "tls_handshake" || out["state"] == "connecting",
            "{out}"
        );
        assert_eq!(changing.media[mode].load(Ordering::SeqCst), 0);
    };
    rejected(1);
    changing.mode.send_replace(2);
    rejected(2);
    let mut after = receiver(&format!("{}/check", backend(1)), &dir, "recovered");
    let timer = Instant::now();
    changing.mode.send_replace(0);
    loop {
        let snap = admin(addr, json!({"command":"snapshot"}));
        if changing.media[0].load(Ordering::SeqCst) >= 2
            && snap["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["destination"] == "changing" && d["state"] == "sending")
        {
            break;
        }
        assert!(timer.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(100));
    }
    let recovery = timer.elapsed();
    let recovered_network = endpoint("changing")["quality"]["network"].clone();
    assert_eq!(recovered_network["ipv6"], false);
    assert!(
        recovered_network["attempts"]
            .as_u64()
            .is_some_and(|n| n > 0)
    );
    assert_ne!(
        endpoint("changing")["connection"],
        checked["check"]["connection"]
    );
    assert!(endpoint("changing")["viewing"].is_null());
    let mut stale = checked.clone();
    stale["check"]["request_id"] = format!("{:032x}", 12).into();
    assert!(send(stale)["error"].is_string());
    assert_eq!(send(checked), saved);
    assert!(endpoint("changing")["viewing"].is_null());
    say("after-rotation");
    std::thread::sleep(Duration::from_secs(4));
    let origin = |id: &str| endpoint(id)["source_origin_ms"].as_i64().unwrap();
    let origins = [origin("plain"), origin("good"), origin("changing")];
    assert_eq!(send(json!({"command":"shutdown"}))["stopping"], true);
    for p in [&mut worker, &mut good, &mut plain, &mut after] {
        done(p);
    }
    assert_eq!(system.media[0].load(Ordering::SeqCst), 0);
    assert_eq!(
        healthy.media[0].load(Ordering::SeqCst),
        1,
        "other target inherited this target's CA"
    );
    let ledger = isolated.path().join(crate::WORKER_PROFILE);
    let record = orange_sessions::record(&ledger, 1, session).unwrap();
    let encrypted = record.outputs.iter().find(|d| d.id == "changing").unwrap();
    assert_eq!(encrypted.transport.as_deref(), Some("rtmps"));
    assert_eq!(
        encrypted.ca_sha256.as_deref(),
        Some(anchor_a.fingerprint().unwrap().as_str())
    );
    let stored = record.viewing;
    assert_eq!(stored.len(), 1);
    assert_eq!(
        stored[0].check.evidence_sha256.as_deref(),
        Some(digest.as_str())
    );
    orange_sessions::export(
        &ledger,
        1,
        session,
        &mut File::create(dir.join("diagnostics.jsonl")).unwrap(),
    )
    .unwrap();
    let mut tracks = vec![];
    for (track, limit) in [("v:0", 0.041), ("a:0", 0.023)] {
        let reference = packets(&dir.join("reference.flv"), track);
        let good = packets(&dir.join("secure.flv"), track);
        let hashes: HashSet<_> = reference
            .iter()
            .map(|p| p["data_hash"].as_str().unwrap())
            .collect();
        let other: HashSet<_> = good
            .iter()
            .map(|p| p["data_hash"].as_str().unwrap())
            .collect();
        assert!(hashes.intersection(&other).count() > 35);
        let mut gap = 0f64;
        for p in [&good, &reference] {
            for pair in p.windows(2) {
                let dt = seconds(&pair[1]) - seconds(&pair[0]);
                assert!(dt > 0. && dt < limit);
                gap = gap.max(dt);
            }
        }
        let recovered = packets(&dir.join("recovered.flv"), track);
        let timeline: std::collections::BTreeMap<_, _> = reference
            .iter()
            .map(|p| {
                (
                    (seconds(p) * 1000.).round() as i64 + origins[0],
                    p["data_hash"].as_str().unwrap(),
                )
            })
            .collect();
        for (capture, origin) in [(&good, origins[1]), (&recovered, origins[2])] {
            let mut matched = 0;
            for p in capture {
                if let Some(expected) =
                    timeline.get(&((seconds(p) * 1000.).round() as i64 + origin))
                {
                    assert_eq!(Some(*expected), p["data_hash"].as_str());
                    matched += 1;
                }
            }
            assert!(matched > 50);
        }
        assert!(
            recovered.len() > 50
                && recovered
                    .iter()
                    .all(|p| hashes.contains(p["data_hash"].as_str().unwrap()))
        );
        if track == "v:0" {
            assert!(recovered[0]["flags"].as_str().unwrap().contains('K'));
        }
        tracks.push(json!({"track":track,"healthy_secure_packets":good.len(),"recovered_packets":recovered.len(),"healthy_max_gap_ms":gap*1000.}));
    }
    for name in ["secure", "before", "recovered"] {
        let file = dir.join(format!("{name}.flv"));
        decode(&file, &["-map", "0:v:0", "-f", "null"]);
        let pcm = decode(&file, &["-map", "0:a:0", "-f", "s16le"]);
        assert!(
            pcm.as_chunks::<2>()
                .0
                .iter()
                .filter(|p| i16::from_le_bytes(**p).unsigned_abs() > 600)
                .count()
                > 3000
        );
    }
    let result = json!({"recovered_network":recovered_network,"scope":"loopback RTMPS to TLS terminators and independent FFmpeg RTMP receivers","root_sha256":anchor_a.fingerprint().unwrap(),
        "hostname_mismatch_attempts":changing.attempts[1].load(Ordering::SeqCst),"wrong_chain_attempts":changing.attempts[2].load(Ordering::SeqCst),
        "system_only_attempts":system.attempts[0].load(Ordering::SeqCst),"unexpected_application_sessions":0,"recovery_seconds":recovery.as_secs_f64(),"tracks":tracks});
    let events = std::fs::read_to_string(dir.join("events.ndjson")).unwrap();
    assert!(!events.contains("must-stay-private") && !events.contains(CONTROL_KEY));
    std::fs::write(
        dir.join("result.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
    eprintln!("{result}");
}

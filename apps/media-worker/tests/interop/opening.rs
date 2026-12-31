//! Hold each outgoing handshake until the real upstream is sending.
//! Compare complete AVC and AAC packet sequences with the local recording.
use super::*;
use std::net::{Shutdown, SocketAddr};
use std::thread;

fn accept(listener: &TcpListener) -> TcpStream {
    listener.set_nonblocking(true).unwrap();
    let limit = Instant::now() + Duration::from_secs(5);
    loop {
        match listener.accept() {
            Ok((socket, peer)) => {
                assert!(peer.ip().is_loopback());
                // Windows inherits the listener mode. The forwarding threads use blocking I/O.
                socket.set_nonblocking(false).unwrap();
                return socket;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < limit => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => panic!("missing sender handshake: {e}"),
        }
    }
}

fn release(mut client: TcpStream, endpoint: SocketAddr) -> thread::JoinHandle<()> {
    assert!(endpoint.ip().is_loopback());
    let mut server = TcpStream::connect(endpoint).unwrap();
    for socket in [&client, &server] {
        socket.set_nodelay(true).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        socket
            .set_write_timeout(Some(Duration::from_secs(10)))
            .unwrap();
    }
    thread::spawn(move || {
        let mut source = server.try_clone().unwrap();
        let mut reply = client.try_clone().unwrap();
        let feedback = thread::spawn(move || {
            let _ = std::io::copy(&mut source, &mut reply);
            let _ = reply.shutdown(Shutdown::Write);
        });
        let _ = std::io::copy(&mut client, &mut server);
        let _ = server.shutdown(Shutdown::Write);
        feedback.join().unwrap();
    })
}

fn check(file: &Path, source: &Path, from: usize) -> Value {
    let frames = verify(file, "320,180");
    let original = packets(source, "v");
    let source_audio = packets(source, "a");
    assert_eq!(original.len(), 110);
    assert_eq!(frames, 110 - from);
    let at = seconds(&original[from]);
    let reference_video: Vec<_> = original[from..]
        .iter()
        .map(|p| p["data_hash"].as_str().unwrap())
        .collect();
    let reference_audio: Vec<_> = source_audio
        .iter()
        .filter(|p| seconds(p) >= at)
        .map(|p| p["data_hash"].as_str().unwrap())
        .collect();
    assert_eq!(hashes(file, "v"), reference_video);
    assert_eq!(hashes(file, "a"), reference_audio);
    json!({"from":from,"frames":frames,"aac_packets":reference_audio.len(),"hashes_matched":true})
}

#[test]
#[ignore = "packaged worker, two controlled RTMP handshakes and FFmpeg"]
fn external_opening_preserves_the_first_idr_only_for_the_current_attempt() {
    for case in ["short", "expired", "toggle", "retry"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let routes = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
        let ports = [0, 1, 2].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
        let [input, a, b] = ports.each_ref().map(|p| p.local_addr().unwrap());
        drop(ports);
        let mut first = receiver(&format!("rtmp://{a}/live/test"), root, "first");
        let mut second = receiver(&format!("rtmp://{b}/live/test"), root, "second");
        let url = |i: usize| format!("rtmp://{}/live", routes[i].local_addr().unwrap());
        let (mut worker, addr) = start_executable(
            &exe(),
            root,
            json!([{"id":"a","server":url(0),"stream_key":"test"},
                {"id":"b","server":url(1),"stream_key":"test"}]),
            json!({"session":session(),"listen":input.to_string(),
                "recording":{"directory":root,"canvas":null,"container":"flv","segment_seconds":60}}),
        );
        let mut upstream = three_second_gop(&format!("rtmp://{input}/live/unused"), "4.4");
        let left = accept(&routes[0]);
        let mut right = accept(&routes[1]);
        let progress = |n| {
            wait(&addr, |s| {
                assert_ne!(s["ingest"]["end"], "publisher", "upstream finished at {n}");
                s["ingest"]["video_packets"].as_u64().unwrap_or(0) >= n
            })
        };
        progress(6);
        let left = release(left, a);
        match case {
            "short" => {
                progress(12);
            }
            "expired" => {
                progress(48);
            }
            "toggle" => {
                let switch = |enabled| {
                    command(
                        &addr,
                        json!({"command":"set_enabled","id":"b","enabled":enabled}),
                    )
                };
                switch(false);
                wait(&addr, |s| s["destinations"][1]["state"] == "stopped");
                drop(right);
                switch(true);
                right = accept(&routes[1]);
            }
            "retry" => {
                drop(right);
                right = accept(&routes[1]);
            }
            _ => unreachable!(),
        }
        let right = release(right, b);
        let live = wait(&addr, |s| {
            if s["ingest"]["end"] == "publisher" {
                let routes = s["destinations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| (&r["state"], &r["error_kind"]))
                    .collect::<Vec<_>>();
                panic!("no live media for {case}, routes {routes:?}");
            }
            s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|t| t["state"] == "sending"))
        });
        let targets = &live["destinations"];
        let start = &targets[0]["quality"]["relay_opening"];
        assert!(start["frames"].as_u64().unwrap() >= 6);
        assert_eq!(targets[0]["quality"]["retries"], 0);
        assert_eq!(targets[1]["quality"]["retries"], u64::from(case == "retry"));
        for i in [0, 1] {
            let kept = i == 0 || case == "short";
            let target = &targets[i];
            assert_eq!(target["quality"]["relay_opening"].is_object(), kept);
            let origin = target["source_origin_ms"].as_u64().unwrap();
            assert!((if kept { 0..=40 } else { 3000..=3040 }).contains(&origin));
        }
        wait_exit(&mut upstream);
        wait(&addr, |s| s["source"] == "idle");
        command(&addr, json!({"command":"shutdown"}));
        wait_exit(&mut worker);
        left.join().unwrap();
        right.join().unwrap();
        wait_exit(&mut first);
        wait_exit(&mut second);
        let log = orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).unwrap();
        assert_eq!(log.lost, 0);
        assert_eq!(log.recordings.len(), 1);
        assert!(log.recordings[0].complete);
        let source = Path::new(&log.recordings[0].path);
        let primary = check(&root.join("first.flv"), source, 0);
        let peer = check(
            &root.join("second.flv"),
            source,
            if case == "short" { 0 } else { 75 },
        );
        println!(
            "Relay opening evidence {}",
            json!({"case":case,"first":primary,"second":peer,
            "first_opening":start,"second_opening":targets[1]["quality"]["relay_opening"],"second_retries":targets[1]["quality"]["retries"]})
        );
    }
}

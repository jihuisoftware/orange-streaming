//! A loopback-only disruption fixture: stop relaying bytes on a connected
//! session without sending a FIN/RST. Neither peer can rely on TCP close.
use super::super::pattern::start_executable;
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn relay(
    listener: tokio::net::TcpListener,
    sink: std::net::SocketAddr,
    mute: Arc<AtomicBool>,
) {
    assert!(sink.ip().is_loopback());
    loop {
        let (mut client, remote) = listener.accept().await.unwrap();
        assert!(remote.ip().is_loopback());
        let mut upstream = tokio::net::TcpStream::connect(sink).await.unwrap();
        client.set_nodelay(true).unwrap();
        upstream.set_nodelay(true).unwrap();
        let (mut a, mut b) = ([0u8; 16384], [0u8; 16384]);
        loop {
            tokio::select! {
                n=client.read(&mut a)=>{
                    let Ok(n)=n else{break};
                    if n==0{break;}
                    if !mute.load(Ordering::SeqCst) && upstream.write_all(&a[..n]).await.is_err(){break;}
                },
                n=upstream.read(&mut b)=>{
                    let Ok(n)=n else{break};
                    if n==0{break;}
                    if !mute.load(Ordering::SeqCst) && client.write_all(&b[..n]).await.is_err(){break;}
                }
            }
        }
    }
}

// Keep the sockets open and relay every byte in order. Pause only the source
// uplink, so the downstream relay still reports "sending" without new media.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "three packaged workers and a loopback-only interruption, no platform"]
async fn stale_media_cannot_confirm_a_viewer_until_the_same_connection_resumes() {
    let exe = PathBuf::from(std::env::var_os("ORANGE_TEST_PROGRAM_WORKER").unwrap());
    let [source, middle, sink] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let port = || {
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
    };
    let end = port();
    let (mut recorder, output_addr) = start_executable(
        &exe,
        sink.path(),
        json!([]),
        json!({"session":session(),"listen":end.to_string(),
        "recording":{"directory":sink.path(),"canvas":null,"segment_seconds":120}}),
    );
    let input = port();
    let dest = |server| json!([{"id":"local","server":format!("rtmp://{server}/live"),"stream_key":"unused"}]);
    let (mut forwarder, addr) = start_executable(
        &exe,
        middle.path(),
        dest(end),
        json!({"session":session(),"listen":input.to_string()}),
    );
    let gate = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let route = gate.local_addr().unwrap();
    let paused = Arc::new(AtomicBool::new(false));
    let hold = paused.clone();
    let pipe = tokio::spawn(async move {
        let (mut client, remote) = gate.accept().await.unwrap();
        assert!(remote.ip().is_loopback() && input.ip().is_loopback());
        let mut next = tokio::net::TcpStream::connect(input).await.unwrap();
        let (mut reader, mut replies) = client.split();
        let (mut back, mut writer) = next.split();
        let mut packet = [0; 16384];
        tokio::select! {
            _=tokio::io::copy(&mut back,&mut replies)=>{},
            _=async {
                while let Ok(n) = reader.read(&mut packet).await {
                    if n == 0 {break}
                    while hold.load(Ordering::SeqCst) {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                    if writer.write_all(&packet[..n]).await.is_err() {break}
                }
            }=>{}
        }
    });
    let (mut generator, source_addr) = start_executable(
        &exe,
        source.path(),
        dest(route),
        json!({"test_pattern":{"tone":true},"session":session()}),
    );
    let clock = |s: &Value| s["recording"]["duration_ms"].as_u64().unwrap_or(0);
    let before = clock(&wait(&output_addr, |s| clock(s) > 1600));
    let state = wait(&addr, |s| s["destinations"][0]["state"] == "sending");
    let link = state["destinations"][0]["connection"].as_i64().unwrap();
    let check = |n: u32| {
        json!({"command":"viewer_check","session_id":ID,"check":{
        "request_id":format!("{n:032x}"),"connection":link,"destination":"local",
        "picture":true,"sound":true,"receiver":"controlled_receiver"}})
    };
    let saved = admin(&addr, check(1));
    assert!(saved["observation"].is_object(), "{saved}");
    paused.store(true, Ordering::SeqCst);
    let frozen = wait(&addr, |s| {
        s["destinations"][0]["progress_age_ms"]
            .as_u64()
            .is_some_and(|n| n > 3100)
    });
    let old = &frozen["destinations"][0];
    assert_eq!(old["connection"], link);
    assert_eq!(old["state"], "sending");
    assert!(admin(&addr, check(2))["error"].is_string());
    // Retrying an already committed request is an idempotent read, not a new check.
    assert_eq!(admin(&addr, check(1)), saved);
    paused.store(false, Ordering::SeqCst);
    let resumed = wait(&addr, |s| {
        s["destinations"][0]["progress_age_ms"]
            .as_u64()
            .is_some_and(|n| n < 1000)
    });
    let resumed_output = &resumed["destinations"][0];
    assert_eq!(
        resumed_output["connection"], link,
        "resumed {resumed_output}"
    );
    let after = clock(&wait(&output_addr, |s| clock(s) > before + 3800));
    let steady = admin(&addr, json!({"command":"snapshot"}));
    let current = &steady["destinations"][0];
    assert_eq!(current["connection"], link, "after catch-up {current}");
    assert_eq!(current["quality"]["lagged_packets"], 0);
    assert_eq!(current["quality"]["retries"], 0);
    assert!(admin(&addr, check(3))["observation"].is_object());
    command(&source_addr, json!({"command":"shutdown"}));
    wait_exit(&mut generator);
    pipe.await.unwrap();
    for (worker, control) in [(&mut forwarder, &addr), (&mut recorder, &output_addr)] {
        wait(control, |s| s["source"] == "idle");
        command(control, json!({"command":"shutdown"}));
        wait_exit(worker);
    }
    let log = orange_sessions::record(&middle.path().join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(log.viewing.len(), 2);
    assert!(
        log.viewing
            .iter()
            .all(|v| v.check.request_id != check(2)["check"]["request_id"])
    );
    assert_eq!(log.outputs[0].connections.unchecked, 1);
    let tracks = log.trial.as_ref().unwrap().lanes[0]
        .tracks
        .as_ref()
        .unwrap();
    assert_eq!(tracks.breaks, 2);
    assert_eq!(tracks.simultaneous.periods, 2);
    assert!(
        tracks
            .recent_breaks
            .iter()
            .all(|g| g.connection == link && g.resumed_ms - g.last_ms > 3000)
    );
    println!(
        "Viewer freshness {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"arch":std::env::consts::ARCH,
        "os":std::env::consts::OS,"same_connection":true,"stale_rejected":true,"stalled_ms":old["progress_age_ms"],
        "track_runs":tracks,"controlled":log.viewing.len(),"platform_unchecked":log.outputs[0].connections.unchecked,
        "queue_peak":current["quality"]["queue_peak"],"lagged_packets":current["quality"]["lagged_packets"],
        "received_before_ms":before,"received_after_ms":after})
    );
}

fn output(s: &Value, id: &str) -> Value {
    s["destinations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["destination"] == id)
        .unwrap()
        .clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "two local RTMP paths, synthetic source and isolated recorder"]
async fn silent_transport_recovers_on_fresh_video_and_keeps_other_sends_continuous() {
    let exe = PathBuf::from(std::env::var_os("ORANGE_TEST_PROGRAM_WORKER").unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let receiver_tmp = tempfile::tempdir().unwrap();
    let healthy = TcpListener::bind("127.0.0.1:0").unwrap();
    let input = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let clean = healthy.local_addr().unwrap();
    drop(healthy);
    let mut good = receiver(&format!("rtmp://{clean}/live/play"), tmp.path(), "healthy");
    let (mut ingest, ingest_addr) = start_executable(
        &exe,
        receiver_tmp.path(),
        json!([]),
        json!({
            "session":session(),"listen":input.to_string(),"recording":{"directory":receiver_tmp.path(),"canvas":null,"segment_seconds":120}
        }),
    );
    let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let route = proxy.local_addr().unwrap();
    let mute = Arc::new(AtomicBool::new(false));
    let connection = tokio::spawn(relay(proxy, input, mute.clone()));
    let (mut worker, addr) = start_executable(
        &exe,
        tmp.path(),
        json!([
            {"id":"a","server":format!("rtmp://{clean}/live"),"stream_key":"play","canvas":"landscape"},
            {"id":"b","server":format!("rtmp://{route}/live"),"stream_key":"unused","canvas":"landscape"}
        ]),
        json!({"test_pattern":{"tone":true},"session":session(),"recording":settings(tmp.path(),"landscape",120)}),
    );
    let signal = wait(&addr, |s| {
        output(s, "a")["state"] == "sending" && output(s, "b")["quality"]["peer_mode"] == "ping"
    });
    let a = output(&signal, "a")["connection"].clone();
    let mut b = output(&signal, "b")["connection"].clone();
    let mut sends = vec![b.as_i64().unwrap()];
    let mut trials = vec![];
    for round in 1..=2 {
        let loss = Instant::now();
        mute.store(true, Ordering::SeqCst);
        let failure = wait(&addr, |s| output(s, "b")["state"] == "retrying");
        let detect = loss.elapsed();
        assert_eq!(output(&failure, "b")["error_kind"], "peer_timeout");
        assert!(detect < Duration::from_secs(13));
        assert_eq!(output(&failure, "a")["connection"], a);
        // Measure from restoration, not from the first retry or receipt.
        let recovered = Instant::now();
        mute.store(false, Ordering::SeqCst);
        let sent = wait(&addr, |s| {
            output(s, "b")["state"] == "sending" && output(s, "b")["connection"] != b
        });
        let to_send = recovered.elapsed();
        let next = output(&sent, "b");
        b = next["connection"].clone();
        sends.push(b.as_i64().unwrap());
        let part = wait(&ingest_addr, |s| {
            s["recording"]["state"] == "recording" && s["recording"]["parts"] == round + 1
        });
        let file = part["recording"]["path"].as_str().unwrap();
        loop {
            let out = tool("ffmpeg")
                .args([
                    "-nostdin",
                    "-v",
                    "error",
                    "-probesize",
                    "32768",
                    "-analyzeduration",
                    "100000",
                    "-i",
                    file,
                    "-frames:v",
                    "1",
                    "-an",
                    "-vf",
                    "scale=16:16",
                    "-pix_fmt",
                    "gray",
                    "-f",
                    "rawvideo",
                    "-",
                ])
                .output()
                .unwrap();
            if out.status.success()
                && out.stdout.len() == 256
                && out.stdout.iter().max() > out.stdout.iter().min()
            {
                break;
            }
            assert!(
                recovered.elapsed() < Duration::from_secs(12),
                "no decodable picture"
            );
            std::thread::sleep(Duration::from_millis(80));
        }
        let decode_ms = recovered.elapsed().as_millis();
        assert!(decode_ms < 30000);
        let stable = wait(&addr, |s| {
            output(s, "b")["quality"]["peer_mode"] == "ping"
                && output(s, "b")["quality"]["media_kbps"].is_number()
        });
        assert_eq!(output(&stable, "a")["connection"], a);
        assert_eq!(output(&stable, "a")["quality"]["skipped_frames"], 0);
        assert_eq!(output(&stable, "a")["quality"]["retries"], 0);
        assert_eq!(output(&stable, "b")["connection"], b);
        assert_eq!(output(&stable, "b")["quality"]["retries"], round);
        assert_eq!(stable["recording"]["parts"], 1);
        let result = json!({"detected_ms":detect.as_millis(),"send_ms":to_send.as_millis(),"decoded_ms":decode_ms,
            "connect_ms":next["quality"]["connect_ms"],"keyframe_wait_ms":next["quality"]["keyframe_wait_ms"],
            "origin_ms":next["source_origin_ms"],"rtt_ms":output(&stable,"b")["quality"]["ping_rtt_ms"]});
        eprintln!("Reconnected {result}");
        trials.push(result);
        std::thread::sleep(Duration::from_millis(700));
    }
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    wait_exit(&mut good);
    wait(&ingest_addr, |s| s["source"] == "idle");
    command(&ingest_addr, json!({"command":"shutdown"}));
    wait_exit(&mut ingest);
    connection.abort();
    let profile = crate::WORKER_PROFILE;
    let record = orange_sessions::record(&tmp.path().join(profile), 1, ID).unwrap();
    let received = orange_sessions::record(&receiver_tmp.path().join(profile), 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert_eq!(received.recordings.len(), 3);
    let mut segments = vec![];
    for part in &received.recordings {
        assert!(part.complete);
        segments.push(verify(Path::new(&part.path), "1280,720"));
    }
    let local = verify(Path::new(&record.recordings[0].path), "1280,720");
    let healthy = verify(&tmp.path().join("healthy.flv"), "1280,720");
    assert!(healthy.abs_diff(local) <= 26);
    let interrupted = record.outputs.iter().find(|o| o.id == "b").unwrap();
    assert_eq!(record.lost, 0);
    for route in &record.outputs {
        let links = &route.connections;
        assert_eq!(links.total, links.unchecked);
        assert_eq!(links.total, if route.id == "a" { 1 } else { 3 });
        assert_eq!(
            links.recent.iter().map(|l| l.media_bytes).sum::<u64>(),
            route.bytes
        );
        assert_eq!(
            route.minutes.iter().map(|m| m.media_bytes).sum::<u64>(),
            route.bytes
        );
        assert!(links.recent.iter().all(|l| matches!(
            (l.first_report_ms,l.last_progress_ms,l.closed_ms),
            (Some(first),Some(last),Some(end)) if first<=last && last<=end
        )));
    }
    let history = &interrupted.connections.recent;
    assert_eq!(
        history
            .iter()
            .rev()
            .map(|l| l.connection)
            .collect::<Vec<_>>(),
        sends
    );
    assert!(
        history
            .windows(2)
            .all(|pair| pair[0].first_report_ms >= pair[1].closed_ms)
    );
    assert_eq!(interrupted.interruptions.len(), 2);
    assert!(
        interrupted.interruptions.iter().all(
            |gap| gap.was_sending && gap.outcome == orange_sessions::timeline::Outcome::Resumed
        )
    );
    assert!(
        interrupted.minutes.iter().any(
            |m| m.max_ping_rtt_ms.is_some() && m.max_peer_age_ms.is_some_and(|age| age >= 4000)
        )
    );
    // Session detail is most recent first; our measurements are chronological.
    assert!(interrupted.interruptions[0].start_ms > interrupted.interruptions[1].start_ms);
    for (gap, trial) in interrupted.interruptions.iter().rev().zip(&trials) {
        assert_eq!(
            gap.cause,
            Some(orange_program::viewing::LinkFault::PeerTimeout)
        );
        assert_eq!(gap.connect_ms, trial["connect_ms"].as_u64());
        assert_eq!(gap.keyframe_wait_ms, trial["keyframe_wait_ms"].as_u64());
    }
    let mut bytes = vec![];
    orange_sessions::export(&tmp.path().join(profile), 1, ID, &mut bytes).unwrap();
    let diag = String::from_utf8(bytes).unwrap();
    assert_eq!(diag.matches("\"cause\":\"peer_timeout\"").count(), 2);
    assert_eq!(diag.matches("\"type\":\"output_connection\"").count(), 4);
    assert!(!diag.contains("127.0.0.1") && !diag.contains("unused"));
    let review = record.trial.as_ref().unwrap();
    assert_eq!(review.pairs[0].av_overlap.as_ref().unwrap().periods, 3);
    let good = review
        .lanes
        .iter()
        .find(|l| l.id == "a")
        .unwrap()
        .tracks
        .as_ref()
        .unwrap();
    assert_eq!(good.simultaneous.periods, 1);
    assert_eq!(good.video.packets, healthy as u64);
    assert_eq!(good.breaks, 0);
    let report = json!({"review":review,"trials":trials,"healthy_frames":healthy,"recorded_frames":local,"received_parts":segments,
        "healthy_connection":a,"interrupted_connections":history,"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS});
    println!("{report}");
    if let Some(root) = evidence("silent-link") {
        std::fs::write(
            root.join("result.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
    }
}

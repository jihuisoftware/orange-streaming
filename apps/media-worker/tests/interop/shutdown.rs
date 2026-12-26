//! Only synthetic local workers. The receiving end must observe the RTMP
//! command itself. A disconnected socket is not enough evidence.
use super::*;
use crate::{pattern::start_executable, profiles::worker};

fn port() -> std::net::SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}
fn history(path: &Path) -> orange_sessions::Record {
    orange_sessions::record(&path.join(WORKER_PROFILE), 1, ID).unwrap()
}

#[test]
#[ignore = "three packaged workers on loopback, no devices or public platforms"]
fn relay_propagates_shutdown_and_distinguishes_an_abrupt_upstream() {
    let exe = worker();
    let [a, b, c, d] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let endpoint = port();
    let (mut sink, watch) = start_executable(
        &exe,
        c.path(),
        json!([]),
        json!({
            "listen":endpoint.to_string(),"session":session(),
            "recording":{"directory":c.path(),"canvas":null,"container":"mp4","segment_seconds":60}
        }),
    );
    let input = port();
    let target =
        |addr| json!([{"id":"out","server":format!("rtmp://{addr}/live"),"stream_key":"unused"}]);
    // This second target never replies to its RTMP handshake.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut routes = target(endpoint);
    routes.as_array_mut().unwrap().push(json!({"id":"silent",
        "server":format!("rtmp://{}/live",silent.local_addr().unwrap()),"stream_key":"unused"}));
    let (mut relay, desk) = start_executable(
        &exe,
        b.path(),
        routes,
        json!({
            "listen":input.to_string(),"session":session(),
            "recording":{"directory":b.path(),"canvas":null,"container":"mp4","segment_seconds":60}
        }),
    );
    let publish = |home: &Path| {
        start_executable(
            &exe,
            home,
            target(input),
            json!({"test_pattern":{"tone":true},"session":session()}),
        )
    };
    let (mut source, ctrl) = publish(a.path());
    let ready = |n: u64| {
        wait(&watch, |s| {
            s["source"] == "publishing"
                && s["ingest"]["connections"] == n
                && s["ingest"]["video_packets"].as_u64().unwrap_or(0) >= 35
        })
    };
    let ended = |n: u64| {
        let idle = wait(&watch, |s| {
            s["source"] == "idle" && s["ingest"]["connections"] == n
        });
        assert_eq!(idle["ingest"]["end"], "publisher");
        assert!(idle["ingest"]["audio_packets"].as_u64().unwrap() > 30);
        idle["ingest"]["video_packets"].as_u64().unwrap()
    };
    ready(1);
    command(
        &desk,
        json!({"command":"set_enabled","id":"out","enabled":false}),
    );
    let first = ended(1);
    let state = wait(&desk, |s| s["destinations"][0]["state"] == "stopped");
    assert_eq!(state["source"], "publishing");
    command(
        &desk,
        json!({"command":"set_enabled","id":"out","enabled":true}),
    );
    ready(2);
    command(&ctrl, json!({"command":"shutdown"}));
    wait_exit(&mut source);
    let second = ended(2);
    let idle = wait(&desk, |s| s["source"] == "idle");
    assert_eq!(idle["ingest"]["end"], "publisher");
    let (lost, _) = publish(d.path());
    ready(3);
    drop(lost);
    let interrupted = wait(&desk, |s| {
        s["source"] == "idle" && s["ingest"]["connections"] == 2
    });
    assert!(matches!(
        interrupted["ingest"]["end"].as_str(),
        Some("eof" | "error")
    ));
    let lost_state = wait(&watch, |s| {
        s["source"] == "idle" && s["ingest"]["connections"] == 3
    });
    if interrupted["ingest"]["end"] == "error" {
        assert!(matches!(
            lost_state["ingest"]["end"].as_str(),
            Some("eof" | "error")
        ));
    }
    // Close the relay itself with both a live source and a stalled handshake.
    let hold = TcpStream::connect(input).unwrap();
    let last_home = tempfile::tempdir().unwrap();
    let (mut last, latest) = publish(last_home.path());
    ready(4);
    let upstream = admin(&desk, json!({"command":"snapshot"}));
    assert_eq!(upstream["destinations"][1]["destination"], "silent");
    assert_eq!(upstream["destinations"][1]["state"], "connecting");
    let at = Instant::now();
    command(&desk, json!({"command":"shutdown"}));
    wait_exit(&mut relay);
    assert!(at.elapsed() < Duration::from_secs(3));
    let elapsed = at.elapsed().as_millis();
    let fourth = ended(4);
    drop(hold);
    command(&latest, json!({"command":"shutdown"}));
    wait_exit(&mut last);
    command(&watch, json!({"command":"shutdown"}));
    wait_exit(&mut sink);
    let log = history(b.path());
    assert_eq!(log.lost, 0);
    let upstreams: Vec<_> = log
        .events
        .iter()
        .filter(|e| e.2 == "ingest_end")
        .map(|e| e.3.as_str())
        .collect();
    assert_eq!(upstreams.len(), 3);
    assert_eq!(upstreams[0], "本机已停止接收");
    assert_eq!(upstreams[2], "上游已发送结束指令");
    assert!(
        log.events
            .iter()
            .filter(|e| e.2 == "publish_end" && e.3 == "本机已写出结束指令")
            .count()
            >= 3
    );
    assert!(log.recordings.iter().all(|r| r.complete));
    let recorded = history(c.path());
    assert_eq!(recorded.recordings.len(), 4);
    for clip in &recorded.recordings {
        assert!(clip.complete);
        let mut reader = orange_capture::player::Review::open(Path::new(&clip.path), 0).unwrap();
        let mut images = 0;
        let mut peak = 0;
        while let Some(block) = reader.read().unwrap() {
            images += usize::from(block.image.is_some());
            peak = peak.max(block.pcm.iter().map(|s| s.unsigned_abs()).max().unwrap());
        }
        assert!(images >= 20 && peak > 500);
    }
    println!(
        "Relay shutdown {}",
        json!({"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "version":env!("CARGO_PKG_VERSION"),"intentional_video_packets":[first,second,fourth],
        "operator_stop_ms":elapsed,"abrupt_input":interrupted["ingest"]["end"],
        "segments_decoded":recorded.recordings.len(),"lost_events":log.lost})
    );
}

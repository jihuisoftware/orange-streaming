//! A failure on one target must not reconnect a healthy publisher or
//! interrupt its recording. Use only local workers and native decoders.
use super::super::{
    WORKER_PROFILE, admin,
    pattern::{start_executable, wait_exit},
    profiles::worker,
};
use super::{ID, command, session, wait};
use serde_json::{Value, json};
use std::{net::TcpListener, path::Path, time::Instant};

fn verify(root: &Path, wide: bool) -> Value {
    let history = orange_sessions::record(&root.join(WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(history.lost, 0);
    assert_eq!(history.recordings.len(), 1);
    let file = &history.recordings[0];
    assert!(file.complete);
    let mut reader = orange_capture::player::Review::open(Path::new(&file.path), 0).unwrap();
    let mut frames = 0;
    let mut peak = 0;
    while let Some(block) = reader.read().unwrap() {
        if let Some(picture) = block.image {
            assert_eq!(picture.width() > picture.height(), wide);
            frames += 1;
        }
        peak = peak.max(block.pcm.iter().map(|v| v.unsigned_abs()).max().unwrap());
    }
    assert!(frames >= 45 && peak > 500, "frames {frames}, peak {peak}");
    json!({"pictures":frames,"peak":peak})
}

#[test]
#[ignore = "packaged media workers, two loopback receivers, no platform"]
fn manual_retry_is_one_shot_and_keeps_the_healthy_connection() {
    let exe = worker();
    let [source, wide, tall] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let port = || {
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
    };
    let sink = |addr: std::net::SocketAddr, root: &Path| {
        start_executable(
            &exe,
            root,
            json!([]),
            json!({
                "listen":addr.to_string(),"session":session(),
                "recording":{"directory":root,"canvas":null,"container":"mp4","segment_seconds":120}
            }),
        )
    };
    let first = port();
    let (mut a, wide_addr) = sink(first, wide.path());
    let second = port();
    let (mut producer, ctrl) = start_executable(
        &exe,
        source.path(),
        json!([
            {"id":"a","server":format!("rtmp://{first}/live"),"stream_key":"unused","canvas":"landscape"},
            {"id":"b","server":format!("rtmp://{second}/live"),"stream_key":"unused","canvas":"portrait"}
        ]),
        json!({"session":session(),"test_pattern":{"tone":true},
        "recording":{"directory":source.path(),"canvas":"landscape","container":"mp4","segment_seconds":120}}),
    );

    let ticket = |s: &Value| s["destinations"][1]["retry_ticket"].as_u64();
    let cmd = |id: &str, n| json!({"command":"retry_output","id":id,"expected":n,"session_id":ID});
    let waiting = wait(&ctrl, |s| {
        ticket(s).is_some() && s["destinations"][0]["state"] == "sending"
    });
    let healthy = &waiting["destinations"][0]["connection"];
    assert!(healthy.is_number());
    let old = ticket(&waiting).unwrap();
    assert_eq!(admin(&ctrl, cmd("a", old))["error"], "retry changed");
    // Allow automatic retries until the capped window, then bring the
    // original target back. Take the ticket again after the receiver opens.
    wait(&ctrl, |s| {
        s["destinations"][1]["retry_in_ms"]
            .as_u64()
            .is_some_and(|ms| ms > 3200)
    });
    let (mut b, tall_addr) = sink(second, tall.path());
    let pending = admin(&ctrl, json!({"command":"snapshot"}));
    let current = ticket(&pending).unwrap();
    let remaining = pending["destinations"][1]["retry_in_ms"].as_u64().unwrap();
    assert_ne!(old, current);
    assert_eq!(admin(&ctrl, cmd("b", old))["error"], "retry changed");
    let mut stale = cmd("b", current);
    stale["session_id"] = json!("a".repeat(32));
    assert_eq!(admin(&ctrl, stale)["error"], "stale session");
    let now = Instant::now();
    assert_eq!(admin(&ctrl, cmd("b", current))["retry_accepted"], current);
    assert_eq!(admin(&ctrl, cmd("b", current))["error"], "retry changed");
    let live = wait(&ctrl, |s| s["destinations"][1]["state"] == "sending");
    let sent_ms = now.elapsed().as_millis() as u64;
    assert!(sent_ms < remaining, "{sent_ms} ms versus {remaining} ms");
    assert!(ticket(&live).is_none());
    assert_eq!(admin(&ctrl, cmd("b", current))["error"], "retry changed");
    wait(&tall_addr, |s| {
        s["recording"]["duration_ms"]
            .as_u64()
            .is_some_and(|ms| ms > 2200)
    });
    let last = admin(&ctrl, json!({"command":"snapshot"}));
    for snapshot in [&pending, &live, &last] {
        let route = &snapshot["destinations"][0];
        assert_eq!(&route["connection"], healthy);
        assert_eq!(route["quality"]["skipped_frames"], 0);
        assert_eq!(route["quality"]["retries"], 0);
        assert_eq!(snapshot["recording"]["state"], "recording");
    }
    assert_eq!(
        live["destinations"][1]["connection"],
        last["destinations"][1]["connection"]
    );
    command(&ctrl, json!({"command":"shutdown"}));
    wait_exit(&mut producer);
    for (process, addr) in [(&mut a, &wide_addr), (&mut b, &tall_addr)] {
        wait(addr, |s| s["source"] == "idle");
        command(addr, json!({"command":"shutdown"}));
        wait_exit(process);
    }
    let record = orange_sessions::record(&source.path().join(WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(record.outputs.len(), 2);
    for out in &record.outputs {
        assert_eq!(out.connections.total, 1);
        assert_eq!(out.connections.unchecked, 1);
    }
    println!(
        "Manual retry {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"arch":std::env::consts::ARCH,
        "os":std::env::consts::OS,"remaining_ms":remaining,"send_ms":sent_ms,
        "retries":last["destinations"][1]["quality"]["retries"],"healthy_skipped":0,
        "duplicate_rejected":true,"wrong_session_rejected":true,"wide":verify(wide.path(),true),
        "tall":verify(tall.path(),false),"local":verify(source.path(),true)})
    );
}

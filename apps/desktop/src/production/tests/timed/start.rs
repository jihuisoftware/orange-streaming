//! Exercise private folder approval and the worker-owned countdown across
//! controller loss. Both RTMP receivers remain connected throughout.
use super::*;

pub(super) fn events(session: &str) -> Vec<Value> {
    let mut raw = Vec::new();
    orange_sessions::export(&root(), 1, session, &mut raw).unwrap();
    let text = String::from_utf8(raw).unwrap();
    for private in [
        "studio-check",
        "stream_key",
        "127.0.0.1",
        "control_token",
        "private-scheduled",
    ] {
        assert!(!text.contains(private));
    }
    text.lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .filter_map(|r| r.get("recording_start").cloned())
        .collect()
}

#[test]
#[ignore = "packaged worker, isolated profile and two local FFmpeg receivers"]
fn scheduled_recording_starts_while_detached_without_reconnecting() {
    let (dir, mut editor, mut p) = prepare("private-scheduled");
    p.recording = None;
    let listeners = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let addrs = listeners
        .each_ref()
        .map(|s| s.local_addr().unwrap().to_string());
    drop(listeners);
    let mut wide = listen(&dir, &addrs[0], "wide");
    let mut tall = listen(&dir, &addrs[1], "tall");
    p.destinations = vec![
        destination(&addrs[0], Canvas::Landscape),
        destination(&addrs[1], Canvas::Portrait),
    ];
    p.open = true;
    p.timer.arm(60);
    begin(&mut p, &editor);
    let before = wait(current(&p), |s| {
        s["recording"].is_null()
            && s["recording_start"]["revision"] == 0
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|v| v["state"] == "sending"))
    });
    let session = before["session_id"].as_str().unwrap();
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut press = |p: &mut Panel, label: &str| {
        preload::click_in(&ctx, p, &mut editor, label, &["studio-check"])
    };
    let mut schedule = |p: &mut Panel, seconds| {
        p.record_live
            .select(session, 0, dir.clone(), Some(Canvas::Portrait));
        press(p, "定时开录");
        p.record_live.schedule.delay(seconds);
        press(p, "检查定时开录设置");
        p.record_live.schedule.wait();
        press(p, "确认定时开录");
    };
    schedule(&mut p, 30);
    let first = wait(current(&p), |s| s["recording_start"]["revision"] == 1);
    assert!(first["recording"].is_null() && movies(&dir).is_empty());
    assert!(
        current(&p)
            .fixture_command(json!({"command":"start_recording","expected_run":0,
        "recording":default_recording(dir.clone())}))
            .is_err()
    );
    // A delayed retry cannot cancel the replacement.
    let cancel = json!({"command":"schedule_recording","edit":{"action":"cancel","expected":1}});
    current(&p).fixture_command(cancel.clone()).unwrap();
    wait(current(&p), |s| s["recording_start"]["revision"] == 2);
    schedule(&mut p, 3);
    let pending = wait(current(&p), |s| s["recording_start"]["revision"] == 3);
    assert!(pending["recording"].is_null());
    assert_eq!(pending["recording_start"]["target"]["canvas"], "portrait");
    assert!(current(&p).fixture_command(cancel).is_err());
    assert!(movies(&dir).is_empty());
    let _cleanup = background::Cleanup;
    background::detach(&mut p);
    drop(p);
    thread::sleep(Duration::from_millis(6100));
    let mut live = background::reopen(&mut editor);
    let writing = wait(current(&live), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 2100
    });
    assert_eq!(writing["session_id"], session);
    assert_eq!(writing["recording"]["run"], 1);
    assert_eq!(writing["recording"]["canvas"], "portrait");
    assert!(writing["recording_start"]["remaining_ms"].is_null());
    super::super::deferred::observation::report(&writing);
    assert_eq!(ticket(&writing).revision, 1);
    for i in 0..2 {
        assert_eq!(
            writing["destinations"][i]["connection"],
            before["destinations"][i]["connection"]
        );
        assert_eq!(writing["destinations"][i]["quality"]["skipped_frames"], 0);
    }
    stop(&mut live);
    finish(&mut wide);
    finish(&mut tall);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let local = recording::media(&files[0]);
    let streams = ["wide.flv", "tall.flv"].map(|file| recording::media(&dir.join(file)));
    for stream in &streams {
        assert!(
            stream["video_end_ms"].as_i64().unwrap()
                >= local["video_end_ms"].as_i64().unwrap() + 2900
        );
    }
    let report = orange_sessions::record(&root(), 1, session).unwrap();
    assert_eq!(report.lost, 0);
    assert!(report.recordings.len() == 1 && report.recordings[0].complete);
    assert!(
        report
            .outputs
            .iter()
            .all(|o| o.connections.total == 1 && o.retries == 0)
    );
    let history = events(session);
    assert_eq!(history.len(), 4);
    for (i, kind) in ["armed", "cancelled", "armed", "triggered"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(history[i]["action"]["kind"], kind);
        assert_eq!(history[i]["revision"], (i + 1).min(3));
    }
    let elapsed =
        history[3]["elapsed_ms"].as_u64().unwrap() - history[2]["elapsed_ms"].as_u64().unwrap();
    assert!((2999..=3500).contains(&elapsed));
    println!(
        "Recording start evidence {}",
        json!({"elapsed_ms":elapsed,"events":history,
        "detached":true,"recording":local,"streams":streams,"connections_preserved":true,"retries":0,"skips":0})
    );
}

#[test]
#[ignore = "packaged local relay, no upstream or external account"]
fn scheduled_recording_ends_with_the_idle_session_without_starting() {
    let (dir, editor, mut p) = prepare("private-scheduled-end");
    p.recording = None;
    p.external = true;
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .to_string();
    p.destinations.push(destination(&addr, Canvas::Landscape));
    begin(&mut p, &editor);
    let run = current(&p);
    let before = wait(run, |s| {
        s["source"] == "idle" && s["recording_start"]["revision"] == 0
    });
    let id = before["session_id"].as_str().unwrap();
    let mut spec = default_recording(dir.clone());
    let mut arm = json!({"command":"schedule_recording","edit":{"action":"arm","expected":0,"after_run":0,
        "recording":spec,"seconds":30,"canonical":dir.canonicalize().unwrap()}});
    // External inputs use the normal control queue. They do not create
    // a separate scene-operator connection.
    run.send(arm.clone());
    let until = Instant::now() + Duration::from_secs(5);
    while run.state().note.is_none() {
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(run.state().snapshot["recording_start"]["revision"], 0);
    spec.canvas = None;
    arm["edit"]["recording"] = json!(spec);
    run.send(arm);
    let pending = wait(run, |s| s["recording_start"]["revision"] == 1);
    assert!(pending["recording_start"]["target"]["canvas"].is_null());
    stop(&mut p);
    assert!(movies(&dir).is_empty());
    let log = events(id);
    assert_eq!(log.len(), 2);
    assert_eq!(log[1]["action"]["kind"], "ended");
    println!(
        "Idle scheduled recording {}",
        json!({"events":log,"files":0})
    );
}

#[test]
#[ignore = "isolated relay, late synthetic publisher and FFmpeg receiver"]
fn scheduled_recording_on_relay_waits_for_upstream_headers_after_expiry() {
    let (dir, editor, mut relay) = prepare("private-scheduled-relay");
    relay.external = true;
    relay.recording = None;
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .to_string();
    let mut sink = listen(&dir, &addr, "late");
    relay
        .destinations
        .push(destination(&addr, Canvas::Landscape));
    begin(&mut relay, &editor);
    let run = current(&relay);
    let before = wait(run, |s| {
        s["source"] == "idle" && s["recording_start"]["revision"] == 0
    });
    let id = before["session_id"].as_str().unwrap();
    let mut spec = default_recording(dir.clone());
    spec.canvas = None;
    let arm = json!({"command":"schedule_recording","edit":{"action":"arm","expected":0,"after_run":0,
        "recording":spec,"seconds":1,"canonical":dir.canonicalize().unwrap()}});
    run.send(arm);
    let waiting = wait(run, |s| s["recording"]["state"] == "waiting_keyframe");
    assert_eq!(waiting["recording"]["run"], 1);
    assert_eq!(waiting["recording"]["parts"], 0);
    assert!(movies(&dir).is_empty());
    let (input, key) = run.input().unwrap();
    assert!(input.ip().is_loopback());
    let mut target = destination(&input.to_string(), Canvas::Landscape);
    target.key = key.into();
    let (_, publisher_editor, mut publisher) = prepare("scheduled-relay-publisher");
    publisher.room_id = 2;
    publisher.recording = None;
    publisher.destinations.push(target);
    begin(&mut publisher, &publisher_editor);
    let live = wait(run, |s| {
        s["destinations"][0]["state"] == "sending"
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 2800
    });
    assert_eq!(live["session_id"], id);
    stop(&mut publisher);
    stop(&mut relay);
    finish(&mut sink);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let local = recording::media(&files[0]);
    let received = recording::media(&dir.join("late.flv"));
    let history = events(id);
    assert_eq!(history.len(), 2);
    assert_eq!(history[1]["action"]["kind"], "triggered");
    println!(
        "Scheduled relay evidence {}",
        json!({"idle_files":0,"local":local,"received":received,"events":history})
    );
}

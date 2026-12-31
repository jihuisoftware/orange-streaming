//! One approval covers both wall times. Decode real outputs after the
//! entire interval has elapsed without a desktop.
use super::*;

#[test]
#[ignore = "packaged worker, isolated profile and two local receivers"]
fn recording_window_starts_and_seals_without_a_controller() {
    let (dir, mut editor, mut p) = prepare("private-scheduled-window");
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
    p.record_live
        .select(session, 0, dir.clone(), Some(Canvas::Portrait));
    press(&mut p, "定时开录");
    press(&mut p, "指定录制时段");
    let begin_at = chrono::Local::now() + chrono::Duration::seconds(5);
    let end_at = begin_at + chrono::Duration::seconds(6);
    p.record_live
        .schedule
        .period(begin_at.naive_local(), end_at.naive_local());
    press(&mut p, "检查定时开录设置");
    p.record_live.schedule.wait();
    press(&mut p, "确认录制时段");
    let pending = wait(current(&p), |s| {
        s["recording_windows"]["pending"].is_object()
    });
    assert_eq!(
        pending["recording_windows"]["pending"]["start"]["unix_seconds"],
        begin_at.timestamp()
    );
    assert_eq!(
        pending["recording_windows"]["pending"]["end"]["unix_seconds"],
        end_at.timestamp()
    );
    assert!(pending["recording"].is_null());
    assert!(movies(&dir).is_empty());
    let _cleanup = background::Cleanup;
    background::detach(&mut p);
    drop(p);
    thread::sleep((end_at - chrono::Local::now()).to_std().unwrap() + Duration::from_millis(500));
    let mut live = background::reopen(&mut editor);
    let stopped = wait(current(&live), |s| s["recording"]["state"] == "stopped");
    assert_eq!(stopped["recording"]["window_closed"], "deadline");
    assert_eq!(stopped["recording"]["canvas"], "portrait");
    assert_eq!(stopped["session_id"], session);
    assert_eq!(ticket(&stopped).revision, 1);
    for i in 0..2 {
        assert_eq!(
            stopped["destinations"][i]["connection"],
            before["destinations"][i]["connection"]
        );
        assert_eq!(stopped["destinations"][i]["state"], "sending");
        assert_eq!(stopped["destinations"][i]["quality"]["skipped_frames"], 0);
    }
    stop(&mut live);
    finish(&mut wide);
    finish(&mut tall);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let local = recording::media(&files[0]);
    let streams = ["wide.flv", "tall.flv"].map(|f| recording::media(&dir.join(f)));
    assert!((4500..=6200).contains(&local["video_end_ms"].as_u64().unwrap()));
    assert!(
        streams
            .iter()
            .all(|s| s["video_end_ms"].as_u64().unwrap() > 9500)
    );
    let events = start::events(session);
    assert_eq!(events.len(), 3);
    for (i, phase) in ["window_armed", "window_started", "window_closed"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(events[i]["revision"], 1);
        assert_eq!(events[i]["action"]["kind"], phase);
    }
    assert_eq!(events[2]["action"]["reason"], "deadline");
    let delay = events[1]["action"]["observed_ms"].as_i64().unwrap() - begin_at.timestamp() * 1000;
    let held =
        events[2]["elapsed_ms"].as_i64().unwrap() - events[1]["elapsed_ms"].as_i64().unwrap();
    assert!((0..=500).contains(&delay));
    assert!((5800..=6300).contains(&(held + delay)));
    let report = orange_sessions::record(&root(), 1, session).unwrap();
    assert_eq!(report.lost, 0);
    assert!(report.recordings.len() == 1 && report.recordings[0].complete);
    assert!(
        report
            .outputs
            .iter()
            .all(|o| o.connections.total == 1 && o.retries == 0)
    );
    println!(
        "Recording window evidence {}",
        json!({"delay_ms":delay,"held_ms":held,"window_ms":6000,
        "detached":true,"sealed":true,"connections_preserved":true,"skips":0,"retries":0,"local":local,"streams":streams})
    );
}

#[test]
#[ignore = "isolated idle relay, a late upstream publisher and FFmpeg"]
fn recording_window_late_upstream_cannot_reopen_an_expired_run() {
    let (dir, editor, mut relay) = prepare("private-scheduled-late-window");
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
    let at = chrono::Utc::now().timestamp() + 3;
    let endpoint = |seconds| json!({"kind":"at_time","unix_seconds":seconds,"offset_minutes":0});
    let command = json!({"command":"schedule_recording","edit":{"action":"window","expected":0,"after_run":0,
        "window":{"start":endpoint(at),"end":endpoint(at+2)},"recording":spec,"canonical":dir.canonicalize().unwrap()}});
    run.send(command);
    let waiting = wait(run, |s| s["recording"]["state"] == "waiting_keyframe");
    assert!(waiting["recording"]["stop_timer"].is_null());
    assert!(waiting["recording"]["window_stop"].is_object());
    let stopped = wait(run, |s| s["recording"]["state"] == "stopped");
    assert_eq!(stopped["recording"]["window_closed"], "deadline");
    assert_eq!(stopped["recording"]["parts"], 0);
    let (input, key) = run.input().unwrap();
    assert!(input.ip().is_loopback());
    let mut target = destination(&input.to_string(), Canvas::Landscape);
    target.key = key.into();
    let (_, publisher_editor, mut publisher) = prepare("late-window-publisher");
    publisher.room_id = 2;
    publisher.recording = None;
    publisher.destinations.push(target);
    begin(&mut publisher, &publisher_editor);
    let active = wait(run, |s| {
        s["destinations"][0]["state"] == "sending"
            && s["ingest"]["video_packets"].as_u64().unwrap_or(0) > 75
    });
    assert_eq!(active["recording"]["state"], "stopped");
    stop(&mut publisher);
    stop(&mut relay);
    finish(&mut sink);
    let events = start::events(id);
    assert_eq!(events[2]["action"]["reason"], "deadline");
    assert!(movies(&dir).is_empty());
    let received = recording::media(&dir.join("late.flv"));
    println!(
        "Idle recording window {}",
        json!({"files":0,"expired":true,"live_after_expiry":true,"received":received})
    );
}

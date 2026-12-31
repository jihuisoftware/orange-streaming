//! Exercise the actual media worker and verify how the session ended even
//! when no desktop exists to send a shutdown command.
mod recording;
mod start;
mod window;
use super::background::{self, root};
use super::*;
use orange_program::end_timer::{Change, Edit, Status};

fn current(p: &Panel) -> &worker::Run {
    p.active.as_ref().unwrap()
}

fn command(rev: u64, change: Change) -> Value {
    json!({"command":"set_end_timer","edit": Edit{expected:rev,change}})
}

fn ticket(v: &Value) -> Status {
    end_timer::status(v).expect("missing countdown")
}

#[test]
fn countdown_is_opt_in_and_part_of_both_frozen_launch_requests() {
    let dir = tempfile::tempdir().unwrap();
    let mut edit = editor(dir.path());
    let mut p = Panel::new(&mut edit).unwrap();
    p.recording = Some(default_recording(dir.path().into()));
    p.open = true;
    for external in [false, true] {
        p.external = external;
        p.timer = Default::default();
        let frozen = p.config(&edit, &nonce().unwrap()).unwrap();
        assert!(frozen.get("end_after_secs").is_none());
        let mut report = Report::default();
        report.add("检查", StatusPass::Pass, "模拟");
        p.review = Some(Review {
            frozen,
            report: Some(report),
            rx: mpsc::channel().1,
        });
        preload::click(&mut p, &mut edit, "本场定时结束");
        assert!(p.review.is_none());
        preload::click(&mut p, &mut edit, "4 小时");
        let frozen = p.config(&edit, &nonce().unwrap()).unwrap();
        assert_eq!(frozen["end_after_secs"], 14400);
        let mut report = Report::default();
        report.add("检查", StatusPass::Pass, "模拟");
        p.review = Some(Review {
            frozen,
            report: Some(report),
            rx: mpsc::channel().1,
        });
        p.timer.arm(60);
        assert!(p.confirm(&edit, &Default::default()).is_err());
        assert!(p.active.is_none());
    }
}
use orange_program::preflight::Status as StatusPass;

fn complete(panel: &mut Panel) {
    let until = Instant::now() + Duration::from_secs(24);
    loop {
        let state = current(panel).state();
        if let Some(result) = state.result {
            assert_eq!(result, Ok(()));
            assert!(state.timer_ended);
            break;
        }
        assert!(Instant::now() < until, "timer failed to end the controller");
        thread::sleep(Duration::from_millis(40));
    }
    drop(panel.active.take());
}

fn history(id: &str, revisions: usize, segments: usize) -> Value {
    let end = Instant::now() + Duration::from_secs(25);
    let reason = loop {
        if let Some(v) = orange_sessions::background::clean_reason(&root(), 1, id).unwrap() {
            break v;
        }
        assert!(Instant::now() < end, "journal never closed");
        thread::sleep(Duration::from_millis(40));
    };
    assert_eq!(reason, "timer_stop");
    assert!(orange_sessions::background::ended_cleanly(&root(), 1, id).unwrap());
    assert!(!orange_sessions::background::ended_cleanly(&root(), 2, id).unwrap());
    let record = orange_sessions::record(&root(), 1, id).unwrap();
    assert_eq!(record.recordings.len(), segments);
    assert!(record.recordings.iter().all(|r| r.complete && r.bytes > 0));
    let mut export = vec![];
    orange_sessions::export(&root(), 1, id, &mut export).unwrap();
    let text = String::from_utf8(export).unwrap();
    for private in ["studio-check", "127.0.0.1", "stream_key", "control_token"] {
        assert!(!text.contains(private));
    }
    let rows = text
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|r| r["type"] == "event" && r["kind"] == "end_timer")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), revisions + 1);
    let details = rows
        .iter()
        .map(|v| v["end_timer"].clone())
        .collect::<Vec<_>>();
    assert_eq!(details[revisions]["action"]["kind"], "elapsed");
    assert_eq!(details[revisions - 1]["action"]["kind"], "armed");
    for (idx, event) in details.iter().take(revisions).enumerate() {
        assert_eq!(event["revision"], idx + 1);
    }
    assert_eq!(details[revisions]["revision"], revisions);
    let delta = details[revisions]["elapsed_ms"].as_i64().unwrap()
        - details[revisions - 1]["elapsed_ms"].as_i64().unwrap();
    assert!(!root().join(format!(".studio-live-{id}.bin")).exists());
    json!({"reason":reason,"events":details,"last_interval_ms":delta,"segments":record.recordings.iter().map(|r|r.duration_ms).collect::<Vec<_>>()})
}

fn check_interval(v: &Value, seconds: i64) {
    let delta = v["last_interval_ms"].as_i64().unwrap() - 1000 * seconds;
    assert!((-2..=500).contains(&delta), "trigger delay {delta} ms");
}

#[test]
#[ignore = "packaged worker, isolated profile, two local FFmpeg receivers"]
fn detached_scene_seals_recording_and_both_outputs_without_a_desktop() {
    let (dir, mut editor, mut p) = prepare("timed-dual");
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
    assert!(p.timer.seconds().is_none());
    let initial = wait(current(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1800
            && s["destinations"]
                .as_array()
                .is_some_and(|v| v.len() == 2 && v.iter().all(|d| d["state"] == "sending"))
    });
    let id = initial["session_id"].as_str().unwrap();
    assert_eq!(ticket(&initial).revision, 1);
    assert!(ticket(&initial).remaining_ms.unwrap() < 60000);
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let click = |p: &mut Panel, edit: &mut Editor, label: &str| {
        preload::click_in(&ctx, p, edit, label, &["studio-check"])
    };
    click(&mut p, &mut editor, "调整本场定时结束");
    click(&mut p, &mut editor, "取消定时");
    assert_eq!(ticket(&current(&p).state().snapshot).revision, 1);
    click(&mut p, &mut editor, "确认取消定时");
    let cancelled = wait(current(&p), |s| s["end_timer"]["revision"] == 2);
    assert_eq!(ticket(&cancelled).remaining_ms, None);
    let run = current(&p);
    let arm = command(2, Change::Arm { seconds: 6 });
    let requested = Instant::now();
    assert_eq!(
        run.fixture_command(arm.clone()).unwrap()["timer_revision"],
        3
    );
    assert!(run.fixture_command(arm).is_err());
    assert!(run.fixture_command(command(1, Change::Cancel)).is_err());
    assert!(
        run.fixture_command(command(3, Change::Arm { seconds: 0 }))
            .is_err()
    );
    let resumed = wait(run, |s| s["end_timer"]["revision"] == 3);
    assert_eq!(resumed["recording"]["run"], initial["recording"]["run"]);
    let cleanup = background::Cleanup;
    background::detach(&mut p);
    drop(p);
    assert!(root().join(format!(".studio-live-{id}.bin")).is_file());
    let result = history(id, 3, 1);
    let wall = requested.elapsed().as_millis();
    drop(cleanup);
    finish(&mut wide);
    finish(&mut tall);
    check_interval(&result, 6);
    assert_eq!(movies(&dir).len(), 1);
    assert_eq!(result["events"][1]["action"]["kind"], "cancelled");
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"journal":result,"request_to_closed_ms":wall,
        "stale_rejected":true,"duplicate_rejected":true,"detached":true,"timer_expired_without_controller":true});
    fs::write(dir.join("verified.json"), report.to_string()).unwrap();
    println!("Detached timer {report}");
}

#[test]
#[ignore = "packaged worker, temporary recording directory, local RTMP"]
fn external_input_wait_and_rejoin_use_the_worker_deadline() {
    let (dir, mut edit, mut p) = prepare("timed-external");
    p.external = true;
    p.timer.arm(50);
    begin(&mut p, &edit);
    let run = current(&p);
    let idle = wait(run, |s| s["mode"] == "external" && s["source"] == "idle");
    let id = idle["session_id"].as_str().unwrap();
    let (addr, key) = run.input().unwrap();
    assert!(addr.ip().is_loopback());
    let mut destination = destination(&addr.to_string(), Canvas::Landscape);
    destination.key = key.into();
    thread::sleep(Duration::from_millis(850));
    let still_idle = wait(run, |s| {
        s["source"] == "idle"
            && ticket(s).remaining_ms.unwrap() + 500 < ticket(&idle).remaining_ms.unwrap()
    });
    let (input, editor, mut publisher) = prepare("timed-sender");
    publisher.room_id = 2;
    publisher.destinations.push(destination);
    begin(&mut publisher, &editor);
    let live = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 1600
    });
    assert_eq!(live["ingest"]["connections"], 1);
    run.send(command(1, Change::Arm { seconds: 6 }));
    let before = wait(run, |s| s["end_timer"]["revision"] == 2);
    let cleanup = background::Cleanup;
    background::detach(&mut p);
    drop(p);
    thread::sleep(Duration::from_millis(900));
    let mut p = background::reopen(&mut edit);
    let after = current(&p).state().snapshot;
    assert_eq!(after["session_id"], id);
    assert_eq!(ticket(&after).revision, 2);
    assert!(ticket(&after).remaining_ms.unwrap() + 500 < ticket(&before).remaining_ms.unwrap());
    complete(&mut p);
    drop(cleanup);
    stop(&mut publisher);
    let result = history(id, 2, 1);
    check_interval(&result, 6);
    assert_eq!(movies(&dir).len(), 1);
    assert_eq!(movies(&input).len(), 1);
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"journal":result,
        "waiting_ms":ticket(&idle).remaining_ms.unwrap()-ticket(&still_idle).remaining_ms.unwrap(),
        "before_detach_ms":ticket(&before).remaining_ms,"after_attach_ms":ticket(&after).remaining_ms,"controller_confirmed":true});
    fs::write(dir.join("verified.json"), report.to_string()).unwrap();
    println!("External timer {report}");
}

#[test]
#[ignore = "packaged worker, isolated recording and uncontacted loopback destination"]
fn pause_and_deferred_routes_do_not_suspend_the_countdown() {
    let (dir, edit, mut p) = prepare("timed-paused");
    let gate = TcpListener::bind("127.0.0.1:0").unwrap();
    gate.set_nonblocking(true).unwrap();
    p.destinations.push(destination(
        &gate.local_addr().unwrap().to_string(),
        Canvas::Landscape,
    ));
    p.defer_publish = true;
    p.timer.arm(6);
    begin(&mut p, &edit);
    let run = current(&p);
    let recording = wait(run, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 1800
    });
    let id = recording["session_id"].as_str().unwrap();
    run.send(json!({"command":"pause_recording","paused":true,"expected_run":recording["recording"]["run"]}));
    let paused = wait(run, |s| s["recording"]["state"] == "paused");
    assert!(ticket(&paused).remaining_ms.unwrap() > 1000);
    complete(&mut p);
    let result = history(id, 1, 1);
    check_interval(&result, 6);
    assert_eq!(
        gate.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(movies(&dir).len(), 1);
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"journal":result,"deferred_connections":0,"paused_remaining_ms":ticket(&paused).remaining_ms,"controller_confirmed":true});
    fs::write(dir.join("verified.json"), report.to_string()).unwrap();
    println!("Paused timer {report}");
}

#[test]
#[ignore = "packaged worker and private profile"]
fn an_idle_external_input_expires_without_creating_a_recording() {
    let (dir, edit, mut p) = prepare("timed-idle");
    p.external = true;
    p.timer.arm(3);
    begin(&mut p, &edit);
    let waiting = wait(current(&p), |s| {
        s["source"] == "idle" && s["mode"] == "external"
    });
    let id = waiting["session_id"].as_str().unwrap();
    complete(&mut p);
    let journal = history(id, 1, 0);
    check_interval(&journal, 3);
    assert!(movies(&dir).is_empty());
    println!(
        "Idle timer {}",
        json!({"journal":journal,"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"no_recording":true})
    );
}

#[test]
#[ignore = "packaged worker and private recording directory"]
fn cancelling_the_live_countdown_keeps_recording_until_manual_stop() {
    let (dir, mut edit, mut p) = prepare("timer-cancel");
    p.open = true;
    begin(&mut p, &edit);
    let s = wait(current(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 800
    });
    assert_eq!(
        ticket(&s),
        Status {
            revision: 0,
            remaining_ms: None
        }
    );
    assert!(s["recording"].get("stop_timer").is_none());
    assert!(
        current(&p)
            .fixture_command(recording::edit(1, 0, Change::Arm { seconds: 1 }))
            .is_err()
    );
    let id = s["session_id"].as_str().unwrap();
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let click = |p: &mut Panel, editor: &mut Editor, label: &str| {
        preload::click_in(&ctx, p, editor, label, &[])
    };
    click(&mut p, &mut edit, "调整本场定时结束");
    p.timer.arm(3);
    click(&mut p, &mut edit, "设置倒计时");
    click(&mut p, &mut edit, "确认倒计时");
    let armed = wait(current(&p), |s| s["end_timer"]["revision"] == 1);
    let at = Instant::now();
    assert!(ticket(&armed).remaining_ms.unwrap() <= 3000);
    click(&mut p, &mut edit, "取消定时");
    click(&mut p, &mut edit, "确认取消定时");
    let cancelled = wait(current(&p), |s| s["end_timer"]["revision"] == 2);
    assert!(ticket(&cancelled).remaining_ms.is_none());
    thread::sleep(Duration::from_millis(3200));
    let live = wait(current(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0)
            > armed["recording"]["duration_ms"].as_u64().unwrap() + 3000
    });
    assert_eq!(live["session_id"], id);
    assert_eq!(live["recording"]["run"], s["recording"]["run"]);
    let continuous = at.elapsed().as_millis();
    stop(&mut p);
    let record = orange_sessions::record(&root(), 1, id).unwrap();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    assert_eq!(
        record
            .events
            .iter()
            .filter(|row| row.2 == "end_timer")
            .count(),
        2
    );
    assert_eq!(
        orange_sessions::background::clean_reason(&root(), 1, id)
            .unwrap()
            .as_deref(),
        Some("operator_stop")
    );
    let summary = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"armed_ms":3000,
        "continued_ms":continuous,"events":2,"reason":"operator_stop","duration_ms":record.recordings[0].duration_ms});
    fs::write(dir.join("verified.json"), summary.to_string()).unwrap();
    println!("Cancelled timer {summary}");
}

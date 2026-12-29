//! An armed action changes only the reviewed local destinations. The two
//! receiving desks record actual media and never use a public address.
use super::*;
mod windows;
use orange_program::end_timer::publication::{Event, Phase};

fn phase(s: &Value) -> &Value {
    &s["publication"]["schedule"]["event"]["phase"]
}
fn scheduled(p: &Panel, revision: u64) -> Value {
    wait(run(p), |s| {
        s["publication"]["revision"] == revision && phase(s) == "armed"
    })
}
fn arm(p: &mut Panel, e: &mut Editor, open: &str, target: &str, confirm: &str) {
    for label in [open, target, "按指定时刻执行", "填入 5 秒后", confirm] {
        click(p, e, label);
    }
}
fn cancel(n: u64) -> Value {
    json!({"command":"cancel_publication","expected":n})
}
fn schedule(s: &Value, ids: &[&str]) -> Value {
    let mut cmd = edit(s, ids);
    cmd["command"] = "schedule_publication".into();
    cmd["at"] = json!({"kind":"at_time","unix_seconds":chrono::Utc::now().timestamp()+30,"offset_minutes":0});
    cmd
}
fn timeline(room: i64, session: &str) -> Vec<Event> {
    let mut export = vec![];
    orange_sessions::export(&background::root(), room, session, &mut export).unwrap();
    let text = String::from_utf8(export).unwrap();
    assert!(
        !text.contains("127.0.0.1")
            && !text.contains("control_token")
            && !text.contains("stream_key")
    );
    let events = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter_map(|v| v.get("publication_schedule").cloned())
        .map(|v| serde_json::from_value::<Event>(v).unwrap())
        .collect::<Vec<_>>();
    assert!(events.iter().all(|e| e.valid()));
    events
}

#[test]
#[ignore = "packaged studio workers, timed route changes and isolated local recording receivers"]
fn scheduled_publication_rechecks_approval_then_stops_one_route_in_background() {
    let (dir, mut editor, mut p) = prepare("scheduled-publication");
    let (mut a, wide) = ReceiverDesk::plan("scheduled-wide", 2, Canvas::Landscape, None);
    let (mut b, tall) = ReceiverDesk::plan("scheduled-tall", 3, Canvas::Portrait, None);
    let _cleanup = background::Cleanup;
    p.open = true;
    p.destinations = vec![wide, tall];
    p.defer_publish = true;
    begin(&mut p, &editor);
    let before = review_state(&p, 0, 1400);
    let session = before["session_id"].as_str().unwrap();
    assert_eq!(before["publication"]["can_schedule_start"], true);
    let mut bad = schedule(&before, &["target-1"]);
    bad["at"]["unix_seconds"] = 1.into();
    assert!(run(&p).fixture_command(bad).is_err());
    let mut missing = schedule(&before, &["target-1"]);
    missing["permit"] = Value::Null;
    assert!(run(&p).fixture_command(missing).is_err());
    let request = schedule(&before, &["target-1"]);
    run(&p).fixture_command(request.clone()).unwrap();
    let first = scheduled(&p, 1);
    assert!(run(&p).fixture_command(request).is_err());
    assert!(
        run(&p)
            .fixture_command(edit(&first, &["target-2"]))
            .is_err()
    );
    assert!(run(&p).fixture_command(cancel(0)).is_err());
    click(&mut p, &mut editor, "取消定时推流操作");
    let cancelled = review_state(&p, 2, 1500);
    assert_eq!(phase(&cancelled), "cancelled");
    run(&p)
        .fixture_command(schedule(&cancelled, &["target-1"]))
        .unwrap();
    let second = scheduled(&p, 3);
    let levels = &second["mix"];
    run(&p)
        .fixture_command(
            json!({"command":"set_levels","expected":levels["version"],"levels":levels["levels"]}),
        )
        .unwrap();
    let changed = review_state(&p, 4, 1700);
    assert_eq!(phase(&changed), "changed");
    assert_eq!(enabled(&changed), [false, false]);
    a.untouched();
    b.untouched();
    arm(
        &mut p,
        &mut editor,
        "选择推流目标",
        "全选目标",
        "确认定时开推",
    );
    let pending = scheduled(&p, 5);
    assert_eq!(enabled(&pending), [false, false]);
    assert!(
        crate::production::dashboard::headline(&pending)
            .0
            .contains("定时开推")
    );
    let target = pending["publication"]["schedule"]["event"]["at"]["unix_seconds"]
        .as_i64()
        .unwrap()
        * 1000;
    background::detach(&mut p);
    drop(p);
    thread::sleep(Duration::from_millis(500));
    a.listen();
    b.listen();
    assert!(chrono::Utc::now().timestamp_millis() < target);
    for sink in [&a, &b] {
        assert_eq!(
            run(&sink.panel).state().snapshot["ingest"]["connections"],
            0
        );
    }
    thread::sleep(Duration::from_millis(
        (target - chrono::Utc::now().timestamp_millis()).max(0) as u64 + 980,
    ));
    let mut p = background::reopen(&mut editor);
    let active = review_state(&p, 6, 2500);
    assert_eq!(phase(&active), "applied");
    assert_eq!(enabled(&active), [true, true]);
    let first_live = sending(&p, 1);
    let live = sending(&p, 2);
    assert!(
        first_live["destinations"][0]["source_origin_ms"]
            .as_u64()
            .unwrap()
            >= duration(&pending)
    );
    assert_eq!(live["session_id"], session);
    a.recorded(1700);
    b.recorded(1700);
    arm(
        &mut p,
        &mut editor,
        "调整推流目标",
        "目标 1 · 自定义 · 横屏 16:9",
        "确认定时停推",
    );
    let stop_plan = scheduled(&p, 7);
    let remaining = stop_plan["publication"]["schedule"]["remaining_ms"]
        .as_u64()
        .unwrap();
    background::detach(&mut p);
    drop(p);
    thread::sleep(Duration::from_millis(remaining + 700));
    let mut p = background::reopen(&mut editor);
    let done = review_state(&p, 8, duration(&live) + 3000);
    assert_eq!(phase(&done), "applied");
    assert_eq!(enabled(&done), [false, true]);
    assert_eq!(done["recording"]["run"], before["recording"]["run"]);
    assert_eq!(done["recording"]["parts"], 1);
    assert_eq!(
        done["destinations"][1]["connection"],
        live["destinations"][1]["connection"]
    );
    assert!(run(&p).fixture_command(cancel(7)).is_err());
    a.idle(1);
    let later = b.recorded(6400);
    assert_eq!(later["ingest"]["connections"], 1);
    stop_all(&mut p, &mut editor);
    b.idle(1);
    let local = review_state(&p, 9, duration(&done) + 1500);
    assert_eq!(enabled(&local), [false, false]);
    stop(&mut p);
    let wide = a.finish(1);
    let tall = b.finish(1);
    let file = inspect(&dir, 1);
    let record = orange_sessions::record(&background::root(), 1, session).unwrap();
    assert_eq!(record.lost, 0);
    assert_eq!(record.outputs.len(), 2);
    assert!(
        record
            .outputs
            .iter()
            .all(|o| o.retries == 0 && o.connections.total == 1)
    );
    let events = timeline(1, session);
    assert_eq!(
        events.iter().map(|e| e.phase).collect::<Vec<_>>(),
        [
            Phase::Armed,
            Phase::Cancelled,
            Phase::Armed,
            Phase::Changed,
            Phase::Armed,
            Phase::Applied,
            Phase::Armed,
            Phase::Applied
        ]
    );
    assert_eq!(events[5].numbers, [1, 2]);
    assert_eq!(events[7].numbers, [1]);
    eprintln!(
        "Timed publication evidence {}",
        json!({"events":events,
        "before_confirmation_connections":0,"both_starts_detached":true,"stop_detached":true,"continued_connection":true,
        "stale_denied":true,"one_local_file":file,"wide":wide,"tall":tall,"retries":0,"pre_roll_ms":duration(&pending),
        "wide_origin_ms":first_live["destinations"][0]["source_origin_ms"],"duration_ms":duration(&local)})
    );
}

#[test]
#[ignore = "three packaged workers with an external loopback relay and two independent recording jobs"]
fn timed_relay_requires_the_original_ingest_and_a_new_confirmation_after_reconnect() {
    let (dir, mut editor, mut main) = prepare("clock-upstream");
    let (mut receiver, destination) =
        ReceiverDesk::plan("clock-destination", 3, Canvas::Landscape, None);
    let (mut relay, source) =
        ReceiverDesk::plan("clock-relay", 2, Canvas::Landscape, Some(destination));
    main.open = true;
    main.defer_publish = true;
    main.destinations = vec![source];
    begin(&mut main, &editor);
    review_state(&main, 0, 950);
    relay.listen();
    let publish = |p: &mut Panel, e: &mut Editor| {
        for label in ["选择推流目标", "全选目标", "确认开始所选推流"] {
            click(p, e, label);
        }
        sending(p, 1);
    };
    publish(&mut main, &mut editor);
    let input = relay.recorded(1900);
    let session = input["session_id"].as_str().unwrap();
    let stale = schedule(&input, &["target-1"]);
    assert!(run(&relay.panel).try_command(stale.clone()));
    scheduled(&relay.panel, 1);
    stop_all(&mut main, &mut editor);
    relay.idle(1);
    let lost = wait(run(&relay.panel), |s| phase(s) == "changed");
    assert_eq!(enabled(&lost), [false]);
    receiver.untouched();
    review_state(&main, 2, 3200);
    publish(&mut main, &mut editor);
    let reconnected = wait(run(&relay.panel), |s| {
        s["ingest"]["connections"] == 2
            && s["publication"]["permit"].is_object()
            && s["recording"]["state"] == "recording"
            && s["ingest"]["video_packets"]
                .as_u64()
                .is_some_and(|n| n > 50)
    });
    assert_eq!(enabled(&reconnected), [false]);
    let mut prior = stale;
    prior["expected"] = reconnected["publication"]["revision"].clone();
    assert!(run(&relay.panel).try_command(prior));
    let denied = wait(run(&relay.panel), |_| {
        run(&relay.panel).state().note == Some("节目、线路或确认时限已变化，请重新核对推流目标")
    });
    assert_eq!(phase(&denied), "changed");
    assert_eq!(enabled(&denied), [false]);
    receiver.untouched();
    arm(
        &mut relay.panel,
        &mut relay.editor,
        "选择推流目标",
        "全选目标",
        "确认定时开推",
    );
    let armed = scheduled(&relay.panel, 3);
    assert_eq!(enabled(&armed), [false]);
    receiver.listen();
    let live = sending(&relay.panel, 1);
    assert_eq!(phase(&live), "applied");
    assert_eq!(live["ingest"]["connections"], 2);
    receiver.recorded(2000);
    click(&mut relay.panel, &mut relay.editor, "停止全部推流…");
    for label in ["按指定时刻执行", "填入 5 秒后", "确认定时停推"] {
        click(&mut relay.panel, &mut relay.editor, label);
    }
    scheduled(&relay.panel, 5);
    stop_all(&mut main, &mut editor);
    relay.idle(2);
    let cut = wait(run(&relay.panel), |s| s["publication"]["revision"] == 6);
    assert_eq!(phase(&cut), "applied");
    assert_eq!(enabled(&cut), [false]);
    receiver.idle(1);
    stop(&mut main);
    let files = relay.finish(2);
    let out = receiver.finish(1);
    let local = inspect(&dir, 1);
    let events = timeline(2, session);
    assert_eq!(
        events.iter().map(|e| e.phase).collect::<Vec<_>>(),
        [
            Phase::Armed,
            Phase::Changed,
            Phase::Armed,
            Phase::Applied,
            Phase::Armed,
            Phase::Applied
        ]
    );
    eprintln!(
        "Timed relay evidence {}",
        json!({"events":events,"connections_in":2,"connections_out":1,
        "stale_denied":true,"stop_without_source":true,"new_confirmation":true,"relay":files,"receiver":out,"local":local})
    );
}

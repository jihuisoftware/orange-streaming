//! Move one paired cutoff without cycling a publisher or moving its neighbours.
use super::*;
use orange_program::scene::automation::Trigger;

fn cutoff(s: &Value, id: u64) -> i64 {
    let e = &plans(s)
        .iter()
        .find(|p| p["event"]["revision"] == id)
        .unwrap()["event"];
    let pair: Event = serde_json::from_value(e.clone()).unwrap();
    (pair.window().unwrap().1.target_ms().unwrap() / 1000) as i64
}

fn edit_end(s: &Value, id: u64, until: i64) -> Value {
    let previous = cutoff(s, id);
    let at = |seconds| json!({"kind":"at_time","unix_seconds":seconds,"offset_minutes":0});
    json!({"command":"retime_publication","expected":s["publication"]["revision"],"schedule":id,
        "previous":at(previous),"until":at(until),"permit":s["publication"]["permit"]})
}

#[test]
#[ignore = "packaged studio and two loopback receivers with disposable profiles"]
fn change_a_live_cutoff_without_reconnecting_or_moving_another_window() {
    let (dir, mut editor, mut p) = prepare("retime-live");
    let (mut a, wide) = ReceiverDesk::plan("retime-wide", 2, Canvas::Landscape, None);
    let (mut b, tall) = ReceiverDesk::plan("retime-tall", 3, Canvas::Portrait, None);
    let _cleanup = background::Cleanup;
    p.open = true;
    p.destinations = vec![wide, tall];
    p.defer_publish = true;
    begin(&mut p, &editor);
    let before = review_state(&p, 0, 1200);
    let session = before["session_id"].as_str().unwrap();
    assert_eq!(before["publication"]["retime_windows"], true);
    let start = chrono::Utc::now().timestamp() + 6;
    run(&p)
        .fixture_command(window(&before, &["target-1"], start, start + 60))
        .unwrap();
    let one = scheduled(&p, 1);
    let valid = edit_end(&one, 1, start + 12);
    for (key, value) in [
        ("schedule", json!(77)),
        ("expected", json!(0)),
        ("until", json!({"kind":"after","seconds":1})),
        (
            "previous",
            json!({"kind":"at_time","unix_seconds":start+61,"offset_minutes":0}),
        ),
    ] {
        let mut bad = valid.clone();
        bad[key] = value;
        assert!(run(&p).fixture_command(bad).is_err());
    }
    run(&p).fixture_command(valid.clone()).unwrap();
    assert!(run(&p).fixture_command(valid).is_err());
    let two = scheduled(&p, 2);
    assert_eq!(cutoff(&two, 1), start + 12);
    assert_eq!(enabled(&two), [false, false]);
    a.untouched();
    b.untouched();
    run(&p)
        .fixture_command(window(&two, &["target-2"], start + 1, start + 45))
        .unwrap();
    let three = scheduled(&p, 3);
    let stale = edit_end(&three, 1, start + 22);
    a.listen();
    b.listen();
    sending(&p, 1);
    sending(&p, 2);
    let live = review_state(&p, 5, 3500);
    assert_eq!(enabled(&live), [true, true]);
    assert!(run(&p).fixture_command(stale).is_err());
    let mut no_permit = edit_end(&live, 1, start + 22);
    no_permit["permit"] = Value::Null;
    assert!(run(&p).fixture_command(no_permit).is_err());
    let mut wrong = edit_end(&live, 1, start + 22);
    wrong["permit"]["context"]["recording_run"] = json!(999);
    assert!(run(&p).fixture_command(wrong).is_err());
    for label in ["修改停推时间 #1…", "原定后 10 秒", "保留原停推时间"] {
        click(&mut p, &mut editor, label);
    }
    assert_eq!(cutoff(&scheduled(&p, 5), 1), start + 12);
    for label in [
        "修改停推时间 #1…",
        "原定后 10 秒",
        "已核对延长期间的节目和目标",
    ] {
        click(&mut p, &mut editor, label);
    }
    assert_eq!(cutoff(&scheduled(&p, 5), 1), start + 12);
    click(&mut p, &mut editor, "确认延长推流");
    let extended = scheduled(&p, 6);
    assert_eq!(cutoff(&extended, 1), start + 22);
    assert_eq!(cutoff(&extended, 3), start + 45);
    for label in ["修改停推时间 #2…", "填入 5 秒后", "确认提前停推"] {
        click(&mut p, &mut editor, label);
    }
    let shortened = scheduled(&p, 7);
    let early = cutoff(&shortened, 3);
    assert!(early > start + 1 && early < start + 22);
    assert_eq!(cutoff(&shortened, 1), start + 22);
    for i in 0..2 {
        assert_eq!(
            live["destinations"][i]["connection"],
            shortened["destinations"][i]["connection"]
        );
    }
    background::detach(&mut p);
    drop(p);
    b.idle(1);
    let still_live = a.recorded(13500);
    assert_eq!(still_live["ingest"]["connections"], 1);
    a.idle(1);
    let mut p = background::reopen(&mut editor);
    let done = review_state(&p, 9, 19000);
    assert_eq!(done["session_id"], session);
    assert_eq!(done["recording"]["run"], before["recording"]["run"]);
    assert!(plans(&done).is_empty());
    assert_eq!(enabled(&done), [false, false]);
    stop(&mut p);
    let wide = a.finish(1);
    let tall = b.finish(1);
    let local = inspect(&dir, 1);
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
    assert_eq!(events.len(), 11);
    let mut edits = vec![];
    let mut stops = vec![];
    for e in &events {
        if let Phase::Retimed {
            previous: Trigger::AtTime { unix_seconds, .. },
            ..
        } = e.phase
        {
            edits.push((
                e.revision,
                unix_seconds as i64,
                e.window().unwrap().1.target_ms().unwrap() as i64 / 1000,
            ));
        }
        if e.phase == Phase::Applied && e.action == Action::Stop {
            let target = e.at.target_ms().unwrap();
            assert!(e.applied_unix_ms.unwrap() - target < 500);
            stops.push((e.revision, target as i64 / 1000));
        }
    }
    assert_eq!(
        edits,
        [
            (1, start + 60, start + 12),
            (1, start + 12, start + 22),
            (3, start + 45, early)
        ]
    );
    assert_eq!(stops, [(3, early), (1, start + 22)]);
    eprintln!(
        "Revised window evidence {}",
        json!({"events":events,"connections":[1,1],"retries":0,
        "denied_stale":true,"denied_missing_permission":true,"changed_context_denied":true,
        "detached":true,"continued_past_previous_cutoff":true,"local":local,"wide":wide,"tall":tall})
    );
}

#[test]
#[ignore = "three packaged local workers with simulated upstream loss"]
fn relay_cutoff_can_shorten_but_not_extend_after_upstream_loss() {
    let (dir, mut editor, mut main) = prepare("retime-source");
    let (mut receiver, destination) =
        ReceiverDesk::plan("retime-destination", 3, Canvas::Landscape, None);
    let (mut relay, source) =
        ReceiverDesk::plan("retime-relay", 2, Canvas::Landscape, Some(destination));
    main.open = true;
    main.defer_publish = true;
    main.destinations = vec![source];
    begin(&mut main, &editor);
    review_state(&main, 0, 1000);
    relay.listen();
    for label in ["选择推流目标", "全选目标", "确认开始所选推流"] {
        click(&mut main, &mut editor, label);
    }
    sending(&main, 1);
    let before = review_state(&relay.panel, 0, 1800);
    let session = before["session_id"].as_str().unwrap();
    let start = chrono::Utc::now().timestamp() + 4;
    assert!(run(&relay.panel).try_command(window(&before, &["target-1"], start, start + 90)));
    scheduled(&relay.panel, 1);
    receiver.listen();
    let live = sending(&relay.panel, 1);
    assert_eq!(live["publication"]["revision"], 2);
    receiver.recorded(2150);
    let approval = review_state(&relay.panel, 2, 2500);
    let extend = edit_end(&approval, 1, start + 120);
    stop_all(&mut main, &mut editor);
    relay.idle(1);
    assert!(run(&relay.panel).try_command(extend));
    let denied = wait(run(&relay.panel), |_| {
        run(&relay.panel).state().note == Some("节目、线路或确认时限已变化，请重新核对推流目标")
    });
    assert_eq!(cutoff(&denied, 1), start + 90);
    assert!(denied["publication"]["permit"].is_null());
    for label in ["修改停推时间 #1…", "填入 5 秒后", "确认提前停推"] {
        click(&mut relay.panel, &mut relay.editor, label);
    }
    let changed = scheduled(&relay.panel, 3);
    let end = cutoff(&changed, 1);
    assert!(end < start + 90 && end > start);
    let stopped = wait(run(&relay.panel), |s| s["publication"]["revision"] == 4);
    assert_eq!(enabled(&stopped), [false]);
    assert_eq!(phase(&stopped), "applied");
    receiver.idle(1);
    stop(&mut main);
    let bridge = relay.finish(1);
    let sink = receiver.finish(1);
    let local = inspect(&dir, 1);
    let events = timeline(2, session);
    assert_eq!(events.len(), 5);
    assert!(matches!(events[3].phase, Phase::Retimed { .. }));
    assert_eq!(events[4].at.target_ms(), Some(end as u64 * 1000));
    assert_eq!(events[4].phase, Phase::Applied);
    eprintln!(
        "Revised relay evidence {}",
        json!({"events":events,"extension_denied":true,"stop_without_source":true,
        "connections_in":1,"connections_out":1,"local":local,"relay":bridge,"receiver":sink})
    );
}

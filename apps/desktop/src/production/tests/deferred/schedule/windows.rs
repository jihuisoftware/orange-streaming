//! The two receiver desks are independent loopback RTMP servers. Neither
//! receives a connection until its target's approved start.
use super::*;
mod retime;
use orange_program::end_timer::publication::Action;

fn window(s: &Value, ids: &[&str], at: i64, until: i64) -> Value {
    let mut cmd = schedule(s, ids);
    cmd["at"]["unix_seconds"] = at.into();
    cmd["until"] = json!({"kind":"at_time","unix_seconds":until,"offset_minutes":0});
    cmd
}
fn plans(s: &Value) -> &[Value] {
    s["publication"]["schedules"].as_array().unwrap()
}

#[test]
#[ignore = "packaged workers, independent RTMP receivers and isolated studio profiles"]
fn staggered_route_windows_continue_from_a_single_recording_while_detached() {
    let (dir, mut editor, mut p) = prepare("window-studio");
    let (mut a, wide) = ReceiverDesk::plan("window-wide", 2, Canvas::Landscape, None);
    let (mut b, tall) = ReceiverDesk::plan("window-tall", 3, Canvas::Portrait, None);
    let _cleanup = background::Cleanup;
    p.open = true;
    p.destinations = vec![wide, tall];
    p.defer_publish = true;
    begin(&mut p, &editor);
    let before = review_state(&p, 0, 1450);
    let session = before["session_id"].as_str().unwrap();
    assert_eq!(before["publication"]["route_windows"], true);
    let now = chrono::Utc::now().timestamp();
    for until in [now + 5, now + 10, now + 90000] {
        assert!(
            run(&p)
                .fixture_command(window(&before, &["target-1"], now + 10, until))
                .is_err()
        );
    }
    for label in [
        "选择推流目标",
        "目标 1 · 自定义 · 横屏 16:9",
        "按指定时刻执行",
        "填入 5 秒后",
        "同时安排停推",
        "开推后 10 秒",
        "确认推流时段",
    ] {
        click(&mut p, &mut editor, label);
    }
    let first = scheduled(&p, 1);
    let e = &plans(&first)[0]["event"];
    assert_eq!(e["numbers"], json!([1]));
    let start = e["at"]["unix_seconds"].as_i64().unwrap();
    assert_eq!(e["paired_at"]["unix_seconds"], start + 10);
    assert!(
        run(&p)
            .fixture_command(window(
                &first,
                &["target-1", "target-2"],
                start + 3,
                start + 14
            ))
            .is_err()
    );
    for label in [
        "新增定时安排…",
        "目标 2 · 自定义 · 竖屏 9:16",
        "填入 5 秒后",
        "同时安排停推",
        "开推后 10 秒",
        "确认推流时段",
    ] {
        click(&mut p, &mut editor, label);
    }
    let two = scheduled(&p, 2);
    assert_eq!(plans(&two).len(), 2);
    assert!(
        crate::production::dashboard::headline(&two)
            .0
            .contains("2 项安排")
    );
    assert!(run(&p).fixture_command(cancel(2)).is_err());
    click(&mut p, &mut editor, "取消安排 #2");
    let kept = scheduled(&p, 3);
    assert_eq!(plans(&kept).len(), 1);
    assert_eq!(plans(&kept)[0]["event"], *e);
    let cmd = window(&kept, &["target-2"], start + 3, start + 16);
    run(&p).fixture_command(cmd.clone()).unwrap();
    assert!(run(&p).fixture_command(cmd).is_err());
    let armed = scheduled(&p, 4);
    assert_eq!(plans(&armed).len(), 2);
    assert_eq!(enabled(&armed), [false, false]);
    a.listen();
    b.listen();
    background::detach(&mut p);
    drop(p);
    assert!(chrono::Utc::now().timestamp() < start);
    a.recorded(1100);
    assert_eq!(run(&b.panel).state().snapshot["ingest"]["connections"], 0);
    b.recorded(1000);
    a.idle(1);
    let continued = b.recorded(7800);
    assert_eq!(continued["ingest"]["connections"], 1);
    b.idle(1);
    let mut p = background::reopen(&mut editor);
    let local = review_state(&p, 8, duration(&before) + 16000);
    assert_eq!(local["session_id"], session);
    assert_eq!(local["recording"]["run"], before["recording"]["run"]);
    assert_eq!(local["recording"]["parts"], 1);
    assert!(plans(&local).is_empty());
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
    assert_eq!(events.len(), 10);
    assert_eq!(events[2].phase, Phase::Cancelled);
    let applied = events
        .iter()
        .filter(|e| e.phase == Phase::Applied)
        .collect::<Vec<_>>();
    assert_eq!(applied.len(), 4);
    for (i, (revision, number, delta, action)) in [
        (1, 1, 0, Action::Enable),
        (4, 2, 3, Action::Enable),
        (1, 1, 10, Action::Stop),
        (4, 2, 16, Action::Stop),
    ]
    .into_iter()
    .enumerate()
    {
        let item = applied[i];
        assert_eq!(
            (item.revision, item.numbers.as_slice(), item.action),
            (revision, &[number][..], action)
        );
        assert_eq!(item.at.target_ms(), Some(((start + delta) * 1000) as u64));
        assert_eq!(item.window(), applied[i % 2].window());
        assert!(item.applied_unix_ms.unwrap() - item.at.target_ms().unwrap() < 500);
    }
    eprintln!(
        "Staggered route evidence {}",
        json!({"events":events,"connections":[1,1],"retries":0,
        "overlap_denied":true,"cancel_isolated":true,"stale_denied":true,"detached":true,
        "one_local_file":file,"wide":wide,"tall":tall,"duration_ms":duration(&local)})
    );
}

#[test]
#[ignore = "packaged workers and local RTMP receiver"]
fn running_window_only_ends_early_with_an_explicit_stop() {
    let (dir, mut editor, mut p) = prepare("window-early");
    let (mut sink, wide) = ReceiverDesk::plan("window-early-wide", 2, Canvas::Landscape, None);
    p.open = true;
    p.destinations = vec![wide];
    p.defer_publish = true;
    begin(&mut p, &editor);
    let before = review_state(&p, 0, 1400);
    sink.listen();
    let start = chrono::Utc::now().timestamp() + 3;
    let approval = review_state(&p, 0, 1400);
    run(&p)
        .fixture_command(window(&approval, &["target-1"], start, start + 120))
        .unwrap();
    let sent = sending(&p, 1);
    assert_eq!(plans(&sent)[0]["event"]["action"], "stop");
    assert!(run(&p).fixture_command(cancel(2)).is_err());
    for (expected, schedule, stop_now) in [(1, 1, true), (2, 2, true), (2, 1, false)] {
        assert!(run(&p).fixture_command(json!({"command":"cancel_publication","expected":expected,"schedule":schedule,"stop_now":stop_now})).is_err());
    }
    sink.recorded(2100);
    click(&mut p, &mut editor, "立即结束时段 #1");
    sink.idle(1);
    let done = review_state(&p, 3, duration(&sent) + 1700);
    assert!(plans(&done).is_empty());
    assert_eq!(enabled(&done), [false]);
    assert_eq!(done["recording"]["run"], before["recording"]["run"]);
    stop(&mut p);
    let captured = sink.finish(1);
    let local = inspect(&dir, 1);
    let events = timeline(1, before["session_id"].as_str().unwrap());
    assert_eq!(events.len(), 4);
    assert_eq!(events[3].phase, Phase::StoppedEarly);
    eprintln!(
        "Window early stop evidence {}",
        json!({"events":events,"cancel_denied":true,"stale_denied":true,
        "recording_preserved":true,"receiver":captured,"local":local})
    );
}

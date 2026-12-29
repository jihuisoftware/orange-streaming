use super::*;

fn arm_at(op: &mut Operator, run: &Session) -> Snapshot {
    let loaded = op.load(run);
    assert_eq!(loaded.scene["preload"]["clock_take"], true);
    for button in ["指定时刻", "填入 5 秒后", "安排切场…"] {
        op.press(run, button);
    }
    assert!(op.desk.automatic.reviewing());
    op.key(run);
    assert!(op.desk.automatic.reviewing() && !op.desk.pending());
    op.press(run, "确认自动切场");
    let armed = op.wait(run, |s| event(s)["phase"] == "armed");
    assert_eq!(event(&armed)["trigger"]["kind"], "at_time");
    op.frame(run, vec![]);
    armed
}

#[test]
#[ignore = "packaged local Windows room, isolated profile and recorder"]
fn windows_room_clock_take_respects_cover_cancel_and_manual_advance() {
    let dir = folder("clock-room");
    let m = manager();
    let (mut run, _, _) = local_scene(&m, &dir, 1, 1, colour(1, [220, 20, 10]), false);
    let next = colour(2, [15, 210, 30]);
    let mut op = Operator::open(&m, &next);
    let first = arm_at(&mut op, &run);
    op.press(&run, "取消自动切场");
    op.wait(&run, |s| event(s)["phase"] == "cancelled");
    let second = arm_at(&mut op, &run);
    let old = json!({"command":"automatic_scene","session_id":run.1,"revision":event(&first)["revision"],"take_now":true});
    assert!(request(m.address, &m.token, old).is_err());
    set_standby(&run, &second, true);
    let covered = op.wait(&run, |s| {
        event(s)["phase"] == "covered"
            && standby(s)["active"] == true
            && standby(s)["pending"] == false
    });
    assert_eq!(covered.scene["version"], 0);
    set_standby(&run, &covered, false);
    op.wait(&run, |s| {
        standby(s)["active"] == false && standby(s)["pending"] == false
    });
    let third = arm_at(&mut op, &run);
    drop(op);
    let mut op = Operator::open(&m, &colour(3, [40, 60, 70]));
    op.press(&run, "立即切入已安排场景");
    let done = op.wait(&run, |s| s.scene["version"] == 1);
    assert_eq!(done.scene["id"], 2);
    assert_eq!(event(&done)["early"], true);
    let target = event(&third)["trigger"]["unix_seconds"].as_u64().unwrap() * 1000;
    let fired = event(&done)["triggered_unix_ms"].as_u64().unwrap();
    assert!(fired < target);
    thread::sleep(Duration::from_millis(target - fired + 450));
    assert_eq!(run.snapshot().scene["version"], 1);
    let log = history(&mut run);
    assert_eq!(log.len(), 7);
    for (i, phase) in [
        "armed",
        "cancelled",
        "armed",
        "covered",
        "armed",
        "triggered",
        "applied",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(log[i]["phase"], *phase);
    }
    eprintln!(
        "Room clock evidence {}",
        json!({"events":log,"manual_lead_ms":target-fired,
        "stale_revision_denied":true,"no_second_take":true,"recording_sealed":true})
    );
}

#[test]
#[ignore = "packaged Windows room, isolated recording and profile"]
fn room_delay_edits_survive_reopen_and_require_a_current_revision() {
    let dir = folder("room-delay");
    let m = manager();
    let (mut run, _, _) = local_scene(&m, &dir, 1, 1, colour(1, [220, 20, 10]), false);
    let next = colour(2, [15, 210, 30]);
    let mut op = Operator::open(&m, &next);
    let first = op.arm(&run, "确认后计时");
    assert_eq!(event(&first)["trigger"]["seconds"], 10);
    op.press(&run, "暂停切场倒计时");
    let held = op.wait(&run, |s| event(s)["revision"] == 2);
    assert_eq!(event(&held)["delay_change"]["paused"], true);
    drop(op);
    let mut op = Operator::open(&m, &colour(3, [40, 60, 70]));
    op.press(&run, "延长 10 秒");
    let longer = op.wait(&run, |s| event(s)["revision"] == 3);
    assert_eq!(
        event(&longer)["delay_change"]["remaining_48k"],
        event(&held)["delay_change"]["remaining_48k"]
            .as_u64()
            .unwrap()
            + 480_000
    );
    let stale = json!({"command":"adjust_automatic_delay","session_id":run.1,"revision":2,"action":"resume"});
    assert!(request(m.address, &m.token, stale).is_err());
    op.press(&run, "重置为 10 秒");
    let reset = op.wait(&run, |s| event(s)["revision"] == 4);
    assert_eq!(reset.scene["automatic"]["remaining_ms"], 10_000);
    assert_eq!(event(&reset)["delay_change"]["paused"], true);
    op.press(&run, "继续切场倒计时");
    op.wait(&run, |s| event(s)["revision"] == 5);
    op.press(&run, "暂停切场倒计时");
    op.wait(&run, |s| event(s)["revision"] == 6);
    op.press(&run, "立即切入已安排场景");
    let done = op.wait(&run, |s| s.scene["version"] == 1);
    assert_eq!(done.scene["id"], 2);
    assert_eq!(event(&done)["early"], true);
    let log = history(&mut run);
    assert_eq!(log.len(), 8);
    assert_eq!(log[7]["phase"], "applied");
    eprintln!(
        "Room delay evidence {}",
        json!({"events":log,"recording_sealed":true,"stale_rejected":true,"reopened":true})
    );
}

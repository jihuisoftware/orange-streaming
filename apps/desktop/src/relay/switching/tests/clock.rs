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

use super::*;

fn waiting(rounds: u32) -> Request {
    let mut q = list(rounds, 0);
    q.items[0].hold = Hold::Operator {};
    q
}

#[test]
fn only_a_fresh_release_can_leave_a_prepared_operator_hold() {
    let s = current();
    let run = s.start_playlist(waiting(2)).unwrap();
    let release = |revision, gate| s.control_playlist(run, revision, Operation::Release, gate);
    loaded(&s);
    assert!(release(revision(&s), Some(4)).is_err());
    apply(&s, 3840, 2);
    assert!(release(revision(&s), Some(4)).is_err());
    loaded(&s);
    let rev = revision(&s);
    assert!(tick(&s, 48_000 * 3600).is_none());
    assert_eq!(s.status()["id"], 2);
    let ready = snapshot(&s);
    assert!(ready["remaining_ms"].is_null());
    assert_eq!(ready["event"]["wait"], json!({"kind":"operator"}));
    assert!(
        s.control_playlist(run, rev, Operation::Next, Some(4))
            .is_err()
    );
    assert!(release(rev, Some(5)).is_err());
    assert!(release(rev, None).is_err());
    s.control_playlist(run, rev, Operation::Pause, Some(4))
        .unwrap();
    assert!(release(revision(&s), Some(4)).is_err());
    s.control_playlist(run, revision(&s), Operation::Resume, Some(4))
        .unwrap();
    assert!(release(rev, Some(4)).is_err());
    let fresh = revision(&s);
    release(fresh, Some(4)).unwrap();
    assert!(release(fresh, Some(4)).is_err());
    let e: Event = serde_json::from_value(snapshot(&s)["event"].clone()).unwrap();
    assert!(e.valid() && e.phase == Phase::Released);
    let now = 48_000 * 3601;
    apply(&s, now, 3);
    loaded(&s);
    assert!(release(revision(&s), Some(4)).is_err());
    apply(&s, now + 48000, 2);
    loaded(&s);
    assert!(release(fresh, Some(4)).is_err());
    assert!(tick(&s, now + 480000).is_none());
    release(revision(&s), Some(4)).unwrap();
    apply(&s, now + 481920, 3);
    assert_eq!(snapshot(&s)["event"]["phase"], "complete");
    assert_eq!(s.status()["id"], 3);
}

#[test]
fn disarming_keeps_the_operator_hold_but_a_final_pause_never_rearms_it() {
    for disarm in [true, false] {
        let s = current();
        let mut q = waiting(1);
        q.finish_after = Some(q.items[1].hold);
        let run = s.start_playlist(q).unwrap();
        loaded(&s);
        apply(&s, 3840, 2);
        loaded(&s);
        if disarm {
            s.control_playlist(run, revision(&s), Operation::KeepLive, Some(4))
                .unwrap();
        }
        let e: Event = serde_json::from_value(snapshot(&s)["event"].clone()).unwrap();
        assert!(e.awaiting_operator && e.valid() && e.description().contains("等待手动切场"));
        s.control_playlist(run, revision(&s), Operation::Release, Some(4))
            .unwrap();
        apply(&s, 5760, 3);
        if disarm {
            assert_eq!(snapshot(&s)["event"]["phase"], "complete");
        } else {
            s.control_playlist(run, revision(&s), Operation::Pause, Some(4))
                .unwrap();
            let e: Event = serde_json::from_value(snapshot(&s)["event"].clone()).unwrap();
            assert!(e.valid() && !e.awaiting_operator && !e.description().contains("等待手动切场"));
            assert!(
                s.control_playlist(run, revision(&s), Operation::Release, Some(4))
                    .is_err()
            );
        }
    }
}

#[test]
fn operator_hold_cannot_be_a_shutdown_deadline_or_survive_cover() {
    let mut q = waiting(1);
    q.items[1].hold = Hold::Operator {};
    q.finish_after = Some(q.items[1].hold);
    assert!(q.validate(None).is_err());
    let s = current();
    assert!(s.start_playlist(q).is_err());
    let run = s.start_playlist(waiting(0)).unwrap();
    loaded(&s);
    apply(&s, 3840, 2);
    loaded(&s);
    let rev = revision(&s);
    s.advance_auto(5760, None, 0);
    assert_eq!(snapshot(&s)["event"]["phase"], "covered");
    assert!(
        s.control_playlist(run, rev, Operation::Release, Some(4))
            .is_err()
    );
    assert_eq!(s.status()["id"], 2);
}

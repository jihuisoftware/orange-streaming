use super::*;

#[test]
fn retime_keeps_the_preload_and_applies_to_one_visit_only() {
    let s = current();
    let mut q = list(2, 0);
    q.items[0].hold = Hold::Seconds { seconds: 3 };
    let run = s.start_playlist(q).unwrap();
    let change = |seconds| Operation::Retime { seconds };
    assert!(
        s.control_playlist(run, revision(&s), change(4), Some(4))
            .is_err()
    );
    loaded(&s);
    let at = 3840;
    apply(&s, at, 2);
    let job = s.job().unwrap();
    let rev = revision(&s);
    tick(&s, at + 48_000);
    for (id, gate, seconds) in [
        (run + 1, Some(4), 4),
        (run, None, 4),
        (run, Some(3), 4),
        (run, Some(4), 0),
        (run, Some(4), 1),
        (run, Some(4), 3),
        (run, Some(4), u32::MAX),
    ] {
        assert!(s.control_playlist(id, rev, change(seconds), gate).is_err());
        assert_eq!(revision(&s), rev);
    }
    s.control_playlist(run, rev, change(6), Some(4)).unwrap();
    let edit: Event = serde_json::from_value(snapshot(&s)["event"].clone()).unwrap();
    assert_eq!(edit.phase, Phase::Retimed);
    assert_eq!(edit.retimed_from, Some(3));
    assert!(edit.valid() && edit.description().contains("3 → 6"));
    assert!(
        !Event {
            retimed_from: None,
            ..edit
        }
        .valid()
    );
    assert!(
        !Event {
            phase: Phase::Early,
            ..edit
        }
        .valid()
    );
    assert!(
        !Event {
            retimed_from: Some(6),
            ..edit
        }
        .valid()
    );
    assert!(
        !Event {
            wait: Some(Hold::Operator {}),
            ..edit
        }
        .valid()
    );
    assert!(s.control_playlist(run, rev, change(4), Some(4)).is_err());
    assert!(s.current(&job));
    s.install(&job, Some(4), Some(prepare(&s, &job)));
    assert_eq!(snapshot(&s)["hold_window"]["planned_seconds"], 3);
    assert_eq!(snapshot(&s)["remaining_ms"], 5000);
    assert!(snapshot(&s)["event"].get("retimed_from").is_none());
    assert!(tick(&s, at + 3 * 48000).is_none());
    let rev = revision(&s);
    s.control_playlist(run, rev, change(4), Some(4)).unwrap();
    assert_eq!(snapshot(&s)["remaining_ms"], 1000);
    assert!(tick(&s, at + 4 * 48000 - 1).is_none());
    apply(&s, at + 4 * 48000, 3);
    assert_eq!(snapshot(&s)["hold_window"]["planned_seconds"], 1);
    assert_eq!(snapshot(&s)["remaining_ms"], 1000);
    loaded(&s);
    apply(&s, at + 5 * 48000, 2);
    assert_eq!(snapshot(&s)["remaining_ms"], 3000);
    assert!(s.control_playlist(run, rev, change(5), Some(4)).is_err());
    loaded(&s);
    apply(&s, at + 8 * 48000, 3);
    assert_eq!(snapshot(&s)["event"]["phase"], "complete");
}

#[test]
fn retime_never_moves_a_due_take_or_a_confirmed_shutdown() {
    let s = current();
    let run = s.start_playlist(finish_list(1)).unwrap();
    let retime =
        || s.control_playlist(run, revision(&s), Operation::Retime { seconds: 2 }, Some(4));
    loaded(&s);
    apply(&s, 3840, 2);
    // Loading is late. A command cannot resurrect the elapsed interval.
    assert!(tick(&s, 51840).is_none());
    assert!(snapshot(&s)["hold_window"].is_null());
    assert!(retime().is_err());
    loaded(&s);
    let next = tick(&s, 53760).unwrap();
    assert!(retime().is_err());
    s.published(&next.scene, 53760).unwrap();
    assert_eq!(snapshot(&s)["final_hold"], true);
    assert!(retime().is_err());
    assert!(s.advance_auto(53760 + 48000, Some(4), 0));
}

#[test]
fn retime_rejects_operator_holds_and_accepted_early_takes() {
    for hold in [Hold::Operator {}, Hold::Seconds { seconds: 4 }] {
        let s = current();
        let mut q = list(1, 0);
        q.items[0].hold = hold;
        let run = s.start_playlist(q).unwrap();
        loaded(&s);
        apply(&s, 3840, 2);
        loaded(&s);
        let retime =
            || s.control_playlist(run, revision(&s), Operation::Retime { seconds: 3 }, Some(4));
        if hold.operator() {
            assert!(retime().is_err());
            assert!(snapshot(&s)["hold_window"].is_null());
        }
        let action = if hold.operator() {
            Operation::Release
        } else {
            Operation::Next
        };
        s.control_playlist(run, revision(&s), action, Some(4))
            .unwrap();
        assert!(retime().is_err());
        apply(&s, 5760, 3);
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[tokio::test]
async fn retime_while_paused_preserves_the_delayed_card_and_elapsed_fraction() {
    let s = current();
    let run = s.start_playlist(rendered().await).unwrap();
    loaded(&s);
    let at = 3840;
    apply(&s, at, 2);
    loaded(&s);
    tick(&s, at + 19200);
    let control = |op| s.control_playlist(run, revision(&s), op, Some(4));
    control(Operation::Pause).unwrap();
    tick(&s, at + 19200 + 480000);
    assert_eq!(snapshot(&s)["hold_window"]["minimum_seconds"], 2);
    assert!(control(Operation::Retime { seconds: 1 }).is_err());
    control(Operation::Retime { seconds: 3 }).unwrap();
    let state = snapshot(&s);
    assert_eq!(state["paused"], true);
    assert_eq!(state["remaining_ms"], 2600);
    assert_eq!(state["card"]["remaining_ms"], 600);
    assert_eq!(state["hold_window"]["remaining_48k"], 124800);
    control(Operation::Resume).unwrap();
    let due = at + 480000 + 48000;
    assert!(s.card_frame(due - 1, Some(4), false).is_none());
    assert!(s.card_frame(due, Some(4), false).is_some());
    assert!(tick(&s, due + 2 * 48000 - 1).is_none());
    apply(&s, due + 2 * 48000, 3);
}

#[test]
fn retime_is_a_strict_command_and_original_operation_names_still_work() {
    assert_eq!(
        serde_json::from_value::<Operation>(json!("resume")).unwrap(),
        Operation::Resume
    );
    for bad in [
        json!({"retime":{"seconds":3,"title":"private"}}),
        json!({"retime":{"seconds":-1}}),
        json!({"retime":{"seconds":1.5}}),
        json!("retime"),
    ] {
        assert!(serde_json::from_value::<Operation>(bad).is_err());
    }
}

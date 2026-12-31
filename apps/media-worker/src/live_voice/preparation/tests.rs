use super::*;
use crate::live_voice::{Selection, release};

fn question(origin: Origin, model: &str) -> Prompt {
    Prompt::Ask {
        origin,
        model: model.into(),
        question: "private".into(),
        sources: None,
    }
}
#[test]
fn preparation_is_opt_in_and_does_not_create_a_turn_or_pool_timings() {
    let mut s = State::default();
    let cmd = question(Origin::Operator, "private-model");
    s.preparation.arm(1, &cmd);
    assert!(!s.preparation.queue(1));
    s.remember("private-question".into(), "previous".into());
    s.timings.text.last = json!({"direct_turns":10});
    s.timings.speech.last = json!({"direct_turns":3});
    assert!(s.configure_preparation(0, true).is_err());
    s.configure_preparation(1, true).unwrap();
    assert!(s.timings.text.last.is_null() && s.timings.speech.last.is_null());
    assert_eq!(s.memory_revision, 2);
    assert_eq!(s.context_revision, 1);
    for origin in [
        Origin::Audience,
        Origin::Guided,
        Origin::Studio(Selection {
            room_output: false,
            number: 1,
            target: 1,
            connection: 1,
        }),
    ] {
        s.preparation.arm(1, &question(origin, "private-model"));
        assert!(!s.preparation.queue(1));
    }
    s.preparation.arm(2, &cmd);
    assert!(!s.preparation.queue(1));
    assert!(s.preparation.queue(2));
    assert!(!s.preparation.queue(2));
    assert!(s.turn.is_none() && s.pending_stop.is_none());
    assert_eq!(s.history.len(), 1);
    assert_eq!(s.preparation.status()["phase"], "working");
    assert!(!s.preparation.status().to_string().contains("private"));
    s.pending_stop = Some(release::Request::new(1, true));
    assert!(s.configure_preparation(2, false).is_err());
    s.pending_stop = None;
    s.clear_memory(2).unwrap();
    assert_eq!(s.preparation.status()["enabled"], false);
    assert!(s.history.is_empty());
}

#[test]
fn a_late_model_reply_cannot_become_ready_after_new_work_or_revocation() {
    for action in ["question", "clear", "disable", "failure", "success"] {
        let mut s = State::default();
        s.configure_preparation(0, true).unwrap();
        let model = "private-model";
        let cmd = question(Origin::Operator, model);
        let serial = s.preparation.serial;
        s.preparation.phase = Phase::Running;
        match action {
            "question" => s.abandon(),
            "clear" => s.clear_memory(1).unwrap(),
            "disable" => s.configure_preparation(1, false).unwrap(),
            _ => {}
        }
        s.preparation
            .complete(serial, model.into(), 123, action != "failure");
        s.preparation.complete(serial, model.into(), 456, true);
        assert_eq!(
            s.preparation.prior_ms(&cmd),
            (action == "success").then_some(123)
        );
        assert_eq!(
            s.preparation.prior_ms(&question(Origin::Audience, model)),
            None
        );
        assert_eq!(
            s.preparation.prior_ms(&question(Origin::Operator, "other")),
            None
        );
        assert_eq!(s.preparation.completed, u64::from(action == "success"));
        assert!(s.turn.is_none() && s.history.is_empty() && s.timings.running.is_none());
        assert!(!s.preparation.status().to_string().contains("private"));
    }
}

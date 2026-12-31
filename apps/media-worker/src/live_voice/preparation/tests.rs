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
    assert!(!s.preparation.queue(1, Instant::now()));
    s.remember("private-question".into(), "previous".into());
    s.timings.text.last = json!({"direct_turns":10});
    s.timings.speech.last = json!({"direct_turns":3});
    assert!(s.configure_preparation(0, true, None).is_err());
    s.configure_preparation(1, true, None).unwrap();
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
        assert!(!s.preparation.queue(1, Instant::now()));
    }
    s.preparation.arm(2, &cmd);
    assert!(!s.preparation.queue(1, Instant::now()));
    assert!(s.preparation.queue(2, Instant::now()));
    assert!(!s.preparation.queue(2, Instant::now()));
    assert!(s.turn.is_none() && s.pending_stop.is_none());
    assert_eq!(s.history.len(), 1);
    assert_eq!(s.preparation.status()["phase"], "waiting");
    assert!(!s.preparation.status().to_string().contains("private"));
    s.pending_stop = Some(release::Request::new(1, true));
    assert!(s.configure_preparation(2, false, None).is_err());
    s.pending_stop = None;
    s.clear_memory(2).unwrap();
    assert_eq!(s.preparation.status()["enabled"], false);
    assert!(s.history.is_empty());
}

#[test]
fn a_late_model_reply_cannot_become_ready_after_new_work_or_revocation() {
    for action in ["question", "clear", "disable", "failure", "success"] {
        let mut s = State::default();
        s.configure_preparation(0, true, None).unwrap();
        let model = "private-model";
        let cmd = question(Origin::Operator, model);
        let serial = s.preparation.serial;
        s.preparation.phase = Phase::Running;
        match action {
            "question" => s.abandon(),
            "clear" => s.clear_memory(1).unwrap(),
            "disable" => s.configure_preparation(1, false, None).unwrap(),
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

fn waiting(ms: u64) -> (State, Instant) {
    let mut s = State::default();
    s.configure_preparation(0, true, Some(ms)).unwrap();
    s.preparation.arm(4, &question(Origin::Operator, "local"));
    let now = Instant::now();
    assert!(s.preparation.queue(4, now));
    (s, now)
}

#[test]
fn the_first_eligible_tick_releases_exactly_once_at_each_deadline() {
    for ms in FOLLOWUP_DELAYS_MS {
        let (mut s, now) = waiting(ms);
        let due = now + Duration::from_millis(ms);
        if ms > 0 {
            assert!(!s.preparation.advance(due - Duration::from_nanos(1), true));
        }
        assert!(s.preparation.advance(due, true));
        assert!(!s.preparation.advance(due + Duration::from_secs(1), true));
        assert_eq!(s.preparation.status()["phase"], "working");
        assert_eq!(s.preparation.skipped, 0);
    }
}

#[test]
fn before_dispatch_a_new_question_mute_or_click_uses_no_model_request() {
    for cause in ["question", "mute", "click", "delay", "clear"] {
        let (mut s, now) = waiting(1500);
        let ticket = s.preparation.serial;
        match cause {
            "question" => s.abandon(),
            "mute" => assert!(!s.preparation.advance(now, false)),
            "click" => assert!(s.preparation.skip(ticket)),
            "delay" => s.configure_preparation(1, true, Some(3000)).unwrap(),
            "clear" => s.clear_memory(1).unwrap(),
            _ => unreachable!(),
        }
        assert_eq!(s.preparation.attempts, 0);
        assert_eq!(s.preparation.cancelled, 0);
        assert_eq!(s.preparation.skipped, 1);
        assert!(!s.preparation.advance(now + Duration::from_secs(10), true));
        assert!(!s.preparation.skip(ticket));
        assert_eq!(s.preparation.status()["phase"], "idle");
    }
}

#[test]
fn stale_skip_cannot_touch_the_next_job_and_an_edit_retires_timing_samples() {
    let (mut s, now) = waiting(1500);
    let ticket = s.preparation.serial;
    s.timings.text.last = json!({"direct_turns":5});
    assert!(s.configure_preparation(0, true, Some(3000)).is_err());
    assert!(s.configure_preparation(1, true, Some(501)).is_err());
    s.configure_preparation(1, true, Some(1500)).unwrap();
    assert_eq!(s.timings.text.last["direct_turns"], 5);
    assert!(s.preparation.skip(ticket));
    s.preparation.arm(5, &question(Origin::Operator, "local"));
    assert!(s.preparation.queue(5, now));
    assert!(!s.preparation.skip(ticket));
    assert_eq!(s.memory_revision, 1);
    assert!(
        s.preparation
            .advance(now + Duration::from_millis(1500), true)
    );
    let active = s.preparation.serial;
    s.preparation.phase = Phase::Running;
    assert!(s.preparation.skip(active));
    s.preparation.complete(active, "local".into(), 600, true);
    assert_eq!(s.preparation.cancelled, 1);
    assert_eq!(s.preparation.completed, 0);
    assert!(s.preparation.enabled);
    s.configure_preparation(1, true, Some(5000)).unwrap();
    assert!(s.timings.text.last.is_null());
    assert_eq!(s.memory_revision, 2);
    assert_eq!(s.preparation.delay(), 5000);
}

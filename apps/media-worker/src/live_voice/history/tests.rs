use super::*;
use crate::live_voice::{Selection, release};

#[test]
fn shorter_prompts_retain_history_in_order_and_isolate_every_audience() {
    let mut s = State::default();
    for i in 0..8 {
        s.remember(format!("question {i}"), format!("answer {i}"));
    }
    assert_eq!(s.limit(), 6);
    let viewer = Origin::Studio(Selection {
        room_output: false,
        number: 1,
        target: 1,
        connection: 3,
    });
    for limit in [2, 1, 3, 5, 4, 6] {
        let revision = s.memory_revision;
        s.update_limit(revision, limit).unwrap();
        assert_eq!(s.history.len(), 6);
        let selected = Origin::Operator.context(&s);
        assert_eq!(selected.len(), usize::from(limit));
        for (n, pair) in selected.iter().enumerate() {
            let index = 8 - selected.len() + n;
            assert_eq!(pair.question, format!("question {index}"));
            assert_eq!(pair.answer, format!("answer {index}"));
        }
        for origin in [Origin::Guided, Origin::Audience, viewer] {
            assert!(origin.context(&s).is_empty());
        }
    }
    s.update_limit(s.memory_revision, 1).unwrap();
    s.remember("next".into(), "finished".into());
    assert_eq!(s.context(Origin::Operator)[0].answer, "finished");
    s.update_limit(s.memory_revision, 6).unwrap();
    assert_eq!(s.context(Origin::Operator)[0].answer, "answer 3");
    s.clear_memory(s.memory_revision).unwrap();
    assert!(s.context(Origin::Operator).is_empty());
}

#[test]
fn revision_and_pending_stop_protect_changes_and_measurements() {
    let mut s = State::default();
    s.remember("private".into(), "answer".into());
    s.timings.speech.last = json!({"direct_turns":2});
    s.timings.text.last = json!({"direct_turns":3});
    for (rev, n) in [(1, 0), (1, 7), (1, 255), (0, 2)] {
        assert!(s.update_limit(rev, n).is_err());
    }
    s.pending_stop = Some(release::Request::new(3, true));
    assert!(s.update_limit(1, 2).is_err());
    s.pending_stop = None;
    s.update_limit(1, 6).unwrap();
    assert_eq!(s.memory_revision, 1);
    assert_eq!(s.context_revision, 0);
    assert_eq!(s.timings.speech.last["direct_turns"], 2);
    assert_eq!(s.timings.text.last["direct_turns"], 3);
    s.update_limit(1, 2).unwrap();
    assert_eq!(s.memory_revision, 2);
    assert_eq!(s.context_revision, 1);
    assert!(s.timings.speech.last.is_null() && s.timings.text.last.is_null());
    assert!(s.update_limit(1, 1).is_err());
    s.clear_memory(2).unwrap();
    assert_eq!(s.context_revision, 2);
    assert_eq!(s.limit(), 2);
    assert_eq!(State::default().limit(), 6);
}

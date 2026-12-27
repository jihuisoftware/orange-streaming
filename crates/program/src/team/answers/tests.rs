use super::*;
use serde_json::json;

fn stamp(stage: Stage) -> Report {
    Report {
        turn: 3,
        receipt: 8,
        stage,
        start_48k: None,
        onset_48k: None,
        samples: None,
    }
}
#[test]
fn answer_history_must_be_monotonic_and_bound_to_one_turn() {
    let ask = stamp(Stage::Thinking);
    let draft = stamp(Stage::AwaitingReview);
    let speech = Report {
        start_48k: Some(144000),
        onset_48k: Some(144129),
        ..stamp(Stage::Speaking)
    };
    let done = Report {
        stage: Stage::Finished,
        samples: Some(3800),
        ..speech
    };
    assert!(draft.follows(ask) && speech.follows(draft) && done.follows(speech));
    assert!(done.follows(ask));
    assert!(!ask.follows(draft) && !speech.follows(done) && !done.follows(done));
    for stale in [
        Report { turn: 5, ..done },
        Report {
            receipt: 19,
            ..done
        },
        Report {
            onset_48k: None,
            ..done
        },
        Report {
            start_48k: Some(144001),
            ..done
        },
        Report {
            samples: Some(0),
            ..done
        },
        Report {
            samples: Some(u64::MAX),
            ..done
        },
    ] {
        assert!(!stale.follows(speech));
    }
    assert!(!stamp(Stage::Finished).valid());
    assert!(
        !Report {
            stage: Stage::Rejected,
            ..speech
        }
        .valid()
    );
    let mut invalid = json!(done);
    invalid["draft"] = "untrusted".into();
    assert!(serde_json::from_value::<Report>(invalid).is_err());
}
#[test]
fn answer_history_read_is_authorised_as_a_read_only_operation() {
    let op = super::super::Action::AnswerHistory {
        id: 1,
        generation: 2,
        before: None,
    };
    assert!(!op.changes_data());
    assert!(matches!(op.permission(), super::super::Role::Viewer));
}

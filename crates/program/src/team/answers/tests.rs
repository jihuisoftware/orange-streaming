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
fn team_withdrawal_requires_an_unexpired_scoped_receipt_and_exact_turn() {
    let command = Withdrawal {
        withdraw_team_answer: 82,
        valid_until_ms: 6800,
    };
    assert!(command.current(1000));
    assert!(!command.current(6800) && !command.current(0) && !command.current(799));
    assert!(
        !Withdrawal {
            withdraw_team_answer: 0,
            ..command
        }
        .current(1000)
    );
    assert!(
        serde_json::from_value::<Withdrawal>(
            json!({"withdraw_team_answer":82,"valid_until_ms":6000,"lease_until_ms":8000})
        )
        .is_err()
    );
    let p = Report {
        start_48k: Some(2000),
        onset_48k: Some(3480),
        ..stamp(Stage::Cancelled)
    };
    let stop = Silence {
        turn: p.turn,
        receipt: p.receipt,
        sample_48k: 3984,
        had_audio: true,
        release_samples: 144,
        stop_us: 20174,
        encoded_at_ms: Some(875654),
    };
    assert!(stop.confirms(p));
    for wrong in [
        Silence { turn: 8, ..stop },
        Silence { receipt: 9, ..stop },
        Silence {
            release_samples: 145,
            ..stop
        },
        Silence {
            sample_48k: 3600,
            ..stop
        },
        Silence {
            had_audio: false,
            ..stop
        },
    ] {
        assert!(!wrong.confirms(p));
    }
    assert!(!stop.confirms(Report {
        stage: Stage::Speaking,
        ..p
    }));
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

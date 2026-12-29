use super::*;
use std::time::Duration;
#[test]
fn only_operator_insertions_and_questions_may_consume_the_slot_automatically() {
    use super::super::{Origin, Prompt};
    let request = |origin| Prompt::Ask {
        sources: None,
        model: "model".into(),
        question: "question".into(),
        origin,
    };
    assert!(request(Origin::Operator).permits_backup(false));
    assert!(!request(Origin::Audience).permits_backup(false));
    let line = Prompt::Say("sample".into());
    assert!(line.permits_backup(false));
    assert!(!line.permits_backup(true));
    assert!(
        !Prompt::TeamReply {
            receipt: 2,
            text: "sample".into()
        }
        .permits_backup(false)
    );
}

fn prompt() -> State {
    let mut s = State::default();
    let mut turn = replacement(7, vec![], Instant::now() + Duration::from_secs(10));
    turn.ready.clear();
    turn.complete_text = None;
    turn.question = Some("private question".into());
    s.turn = Some(turn);
    s.backup.arm(vec![411; 24000], true).unwrap();
    s
}

#[test]
fn a_failed_answer_never_enters_context_or_reuses_the_approved_clip() {
    let mut s = prompt();
    assert!(!s.use_backup(6));
    assert!(s.use_backup(7));
    assert!(!s.use_backup(7));
    let t = s.turn.as_ref().unwrap();
    assert_eq!(t.id, 7);
    assert_eq!(t.ready.len(), 1);
    assert_eq!(t.ready[0].pcm.len(), 24000);
    assert!(t.ready[0].text.is_empty() && t.question.is_none() && t.team_receipt.is_none());
    assert!(s.backup.pcm.is_none());
    assert!(!s.backup.automatic);
    assert_eq!(s.backup.last.unwrap().reason, Reason::Synthesis);
    s.abandon();
    assert!(s.history.is_empty());
}

#[test]
fn delayed_failures_cannot_use_audio_for_a_started_pending_or_foreign_turn() {
    for n in 0..9 {
        let mut s = prompt();
        let turn = s.turn.as_mut().unwrap();
        match n {
            0 => turn.first_sample = Some(0),
            1 => turn.ready.push_back(Clip {
                text: "earlier".into(),
                pcm: vec![400; 10],
            }),
            2 => turn.review_required = true,
            3 => turn.spoken = "earlier".into(),
            4 => turn.team_receipt = Some(5),
            5 => {
                turn.comment = Some(super::super::Selection {
                    number: 1,
                    target: 1,
                    connection: 1,
                    room_output: true,
                })
            }
            6 => turn.deadline = Instant::now(),
            7 => turn.clauses = 1,
            _ => s.backup.automatic = false,
        }
        assert!(!s.use_backup(7));
        assert!(s.backup.pcm.is_some() && s.backup.last.is_none());
    }
}

#[test]
fn inbound_audio_is_bounded_and_cannot_replace_an_existing_approval() {
    for bad in [
        "@".to_string(),
        STANDARD.encode([42; 15]),
        STANDARD.encode(vec![0; 48000]),
        STANDARD.encode(vec![9; backup_voice::MAX_SAMPLES * 2 + 2]),
    ] {
        assert!(decode(&bad).is_err());
    }
    let mut s = prompt();
    assert!(s.backup.arm(vec![999; 14000], false).is_err());
    assert_eq!(
        s.backup.consume(Reason::Operator, 8).unwrap(),
        vec![411; 24000]
    );
    assert!(s.backup.consume(Reason::Operator, 9).is_none());
}

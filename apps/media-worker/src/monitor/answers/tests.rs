use super::*;
use serde_json::json;

#[test]
fn answer_history_keeps_fast_completions_without_private_content() {
    let mut t = Tracker::default();
    t.observe(&json!({"cue":{"generation":1,"state":"thinking","team_question":18,"utterance":"sensitive"}}));
    t.observe(&json!({"cue":{"generation":1,"state":"awaiting_review","draft":"private"}}));
    t.observe(&json!({"cue":{"generation":1,"state":"approved"}}));
    t.observe(&json!({"cue":{"generation":1,"state":"speaking","start_sample_48k":48015}}));
    t.observe(&json!({"programme_onset":{"generation":1,"sample_48k":48000}}));
    t.observe(&json!({"cue":{"generation":1,"state":"finished","start_sample_48k":48015,"samples":28800,"utterance":"private"}}));
    t.observe(&json!({"cue":{"generation":2,"state":"thinking","draft":"operator input"}}));
    t.observe(&json!({"cue":{"generation":3,"state":"synthesizing","team_reply":23}}));
    t.observe(&json!({"cue":{"generation":1,"state":"failed","error":"private"}}));
    t.observe(&json!({"cue":{"generation":4,"state":"cancelled"}}));
    let v = t.recent();
    assert_eq!(v.len(), 2);
    assert_eq!(
        v[0],
        Report {
            receipt: 18,
            turn: 1,
            stage: Stage::Finished,
            start_48k: Some(48015),
            onset_48k: Some(48000),
            samples: Some(28800)
        }
    );
    assert_eq!((v[1].stage, v[1].receipt), (Stage::Cancelled, 23));
    let raw = json!(v).to_string();
    for marker in [
        "private",
        "sensitive",
        "operator",
        "utterance",
        "draft",
        "error",
    ] {
        assert!(!raw.contains(marker));
    }
}

#[test]
fn answer_history_stays_bounded_across_skipped_generations_and_late_events() {
    let mut t = Tracker::default();
    for i in 1..=50 {
        t.observe(&json!({"cue":{"generation":i,"team_question":i+100,"state":"thinking"}}));
        t.observe(&json!({"cue":{"generation":i,"state":"rejected"}}));
        t.observe(&json!({"cue":{"generation":i,"state":"speaking","start_sample_48k":9999}}));
    }
    let rows = t.recent();
    assert_eq!(rows.len(), WINDOW);
    assert!(
        rows.iter()
            .all(|r| r.stage == Stage::Rejected && r.start_48k.is_none())
    );
    assert_eq!(rows[0].turn, 51 - WINDOW as u64);
}

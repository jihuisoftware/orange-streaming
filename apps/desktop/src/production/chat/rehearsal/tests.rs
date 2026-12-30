use super::super::{AnswerMode, RowId};
use super::*;
use serde_json::{Value, json};

fn state() -> Value {
    json!({"session_id":"demo","mode":"scene","source":"publishing","destinations":[],
        "standby":{"active":false,"pending":false},"manual_answer_version":1,
        "card":{"practice":{"link":42,"last":7}}})
}
fn reject(_: Value) -> bool {
    panic!("no outbound request expected")
}

#[test]
fn a_reserved_target_even_if_disabled_prevents_practice() {
    let mut s = state();
    s["destinations"] = json!([{"destination":"target-1","enabled":false}]);
    assert!(link(&s).is_none());
    let mut desk = Desk::default();
    desk.poll(&s, false, reject);
    assert!(desk.sources.is_empty());
    for (field, value) in [
        ("destinations", Value::Null),
        ("mode", json!("external")),
        ("source", json!("idle")),
        ("card", Value::Null),
        ("session_id", Value::Null),
    ] {
        let mut bad = state();
        bad[field] = value;
        assert!(link(&bad).is_none());
    }
}
#[test]
fn local_input_admission_and_manual_review_are_scoped_to_one_recording_epoch() {
    let mut desk = Desk::default();
    let mut s = state();
    desk.poll(&s, false, reject);
    let src = desk.sources.get_mut(&0).unwrap();
    assert!(src.feed.is_none());
    assert!(src.simulate("  ").is_err() && src.simulate(&"字".repeat(201)).is_err());
    src.simulate("这款试播杯是什么颜色？").unwrap();
    let row = RowId {
        target: 0,
        serial: 0,
    };
    assert!(
        desk.select_answer(row, &s, 1, AnswerMode::Operator, |cmd| {
            assert_eq!(
                cmd["comment"],
                json!({"target":0,"connection":42,"number":8})
            );
            assert!(!cmd.to_string().contains("试播杯"));
            true
        })
        .is_ok()
    );
    s["cue"] = json!({"state":"awaiting_review","manual":true,"comment":{"target":0,"connection":42,"number":8}});
    desk.poll(&s, false, reject);
    assert!(desk.reviewable(&s["cue"]));
    s["card"]["practice"]["link"] = 43.into();
    let mut commands = vec![];
    desk.poll(&s, false, |cmd| {
        commands.push(cmd);
        true
    });
    assert_eq!(commands, [json!({"command":"withdraw_comment","number":8})]);
    assert!(!desk.reviewable(&s["cue"]) && desk.answer.is_none());
    desk.poll(&s, false, reject);
    assert!(desk.rows().is_empty());
    assert_eq!(desk.sources[&0].practice.as_ref().unwrap().link, 43);
}
#[test]
fn repeated_practice_questions_are_local_and_bound_to_one_recording() {
    let mut desk = Desk::default();
    let mut s = state();
    desk.poll(&s, false, reject);
    let source = desk.sources.get_mut(&0).unwrap();
    for viewer in [1, 1, 2, 3] {
        source.practice.as_mut().unwrap().viewer = viewer;
        source.simulate("小猫在哪？").unwrap();
    }
    let groups = super::super::inbox::topics(&desk.rows(), &desk.sources, now());
    assert_eq!((groups[0].accounts, groups[0].ids.len()), (3, 4));
    let ctx = egui::Context::default();
    for label in ["多人同问", "查看原文", "加入候选"] {
        assert!(desk.click_question(&ctx, &s, label, 0).is_none());
    }
    assert_eq!(desk.shortlist().len(), 1);
    assert!(!desk.busy() && desk.sources[&0].feed.is_none());
    s["card"]["practice"]["link"] = 43.into();
    desk.poll(&s, false, reject);
    assert!(desk.rows().is_empty() && desk.shortlist().is_empty());
    assert!(!desk.topics.enabled && desk.topics.opened.is_none());
}

#[test]
fn local_mutes_and_shortlist_leave_the_real_collector_absent() {
    let mut desk = Desk::default();
    let s = state();
    desk.poll(&s, false, reject);
    let src = desk.sources.get_mut(&0).unwrap();
    src.simulate("Hello").unwrap();
    let id = RowId {
        target: 0,
        serial: 0,
    };
    assert!(desk.reorder(id, orange_program::team::shortlist::Change::Add));
    desk.begin_mute(id, &s);
    desk.confirm_mute(&s).unwrap();
    assert!(desk.shortlist().is_empty());
    let src = desk.sources.get_mut(&0).unwrap();
    assert!(src.simulate("still muted").is_err());
    src.practice.as_mut().unwrap().viewer = 2;
    src.simulate("other viewer").unwrap();
    assert!(src.feed.is_none());
    desk.release_with(reject).unwrap();
    assert!(desk.rows().is_empty() && desk.sources[&0].practice.is_none());
}

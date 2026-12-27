use super::*;
use serde_json::json;

#[test]
fn team_withdrawal_watches_only_supported_active_or_newly_dispatched_answers() {
    let mut s = json!({"withdrawal_version":1,"answer_progress":[
        {"turn":1,"receipt":24,"stage":"cancelled"},
        {"turn":2,"receipt":29,"stage":"speaking","start_48k":2400}
    ]});
    let mut cmd = json!({"receipt":42,"operator_command":{"command":"ask"}});
    assert_eq!(Watch::new(&s, Some(&cmd)).0, [29]);
    cmd["operator_command"]["audience"] = true.into();
    assert_eq!(Watch::new(&s, Some(&cmd)).0, [29, 42]);
    cmd["operator_command"] = json!({"command":"team_reply"});
    assert_eq!(Watch::new(&s, Some(&cmd)).0, [29, 42]);
    cmd["receipt"] = 29.into();
    assert_eq!(Watch::new(&s, Some(&cmd)).0, [29]);
    s["withdrawal_version"] = Value::Null;
    assert!(Watch::new(&s, Some(&cmd)).0.is_empty());
    s["withdrawal_version"] = 1.into();
    s["answer_progress"] = json!([]);
    assert!(Watch::new(&s, None).0.is_empty());
    cmd["operator_command"] = json!({"command":"speak"});
    assert!(Watch::new(&s, Some(&cmd)).0.is_empty());
}

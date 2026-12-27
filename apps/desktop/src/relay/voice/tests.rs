use super::*;
mod live;

fn snapshot(mode: &str) -> Value {
    json!({"mode":mode,"source":"publishing","destinations":[],"session_id":"sample","standby":{"revision":2,"active":false,"pending":false,"fallback":false},
        "handoff":{"revision":4,"pending":false,"human":false},
        "voice_input":{"version":1,"review":true},
        "scene":{"version":6,"pending":false,"host_present":true,"renderer_pid":91},
        "programme":{"rendering":true,"renderer_pid":48},"cue":{"generation":5,"state":"idle","draft":"not needed"},
        "dialogue_memory":{"revision":1,"busy":false,"turns":2},
        "mix":{"switchable":true,"version":7,"question_input":{"ticket":0,"sample_48k":null}}})
}
#[test]
fn room_voice_follows_only_a_live_local_presenter() {
    for mode in ["native", "scene"] {
        let v = snapshot(mode);
        let mut s: Snapshot = serde_json::from_value(v.clone()).unwrap();
        let view = s.voice_state().unwrap();
        assert_eq!(
            view["programme"]["renderer_pid"],
            if mode == "native" { 48 } else { 91 }
        );
        assert_eq!(view["handoff"]["revision"], 4);
        assert!(!view.to_string().contains("not needed"));
        s.received -= Duration::from_secs(4);
        assert!(s.voice_state().is_none());
        for (name, field, value) in [
            ("handoff", "pending", json!(true)),
            ("handoff", "human", json!(true)),
            ("standby", "active", json!(true)),
            ("standby", "pending", json!(true)),
            ("standby", "fallback", json!(true)),
            ("cue", "state", json!("awaiting_review")),
            (
                if mode == "native" {
                    "programme"
                } else {
                    "scene"
                },
                "renderer_pid",
                Value::Null,
            ),
        ] {
            let mut bad = v.clone();
            bad[name][field] = value;
            assert!(
                serde_json::from_value::<Snapshot>(bad)
                    .unwrap()
                    .voice_state()
                    .is_none()
            );
        }
    }
    for mode in ["test_pattern", "external"] {
        let s: Snapshot = serde_json::from_value(snapshot(mode)).unwrap();
        assert!(s.voice_state().is_none());
    }
}
#[test]
fn room_voice_does_not_assume_an_older_worker_can_protect_a_question() {
    let mut old = snapshot("native");
    old.as_object_mut().unwrap().remove("voice_input");
    let s: Snapshot = serde_json::from_value(old).unwrap();
    assert!(s.voice_state().unwrap()["mix"]["question_input"].is_null());
}

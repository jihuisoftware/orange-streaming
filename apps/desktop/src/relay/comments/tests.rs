use super::*;
mod live;

fn room(mode: &str) -> Snapshot {
    serde_json::from_value(json!({"source":"publishing","mode":mode,"destinations":[],
        "session_id":"first","room_comments":{"version":1,"last":12},
        "mix":{"question_input":{"ticket":0}},
        "standby":{"revision":2,"active":false,"pending":false,"fallback":false},
        "handoff":{"revision":5,"pending":false,"human":false},
        "scene":{"version":3,"pending":false,"host_present":true,"renderer_pid":23},
        "programme":{"rendering":true,"renderer_pid":84},"cue":{"state":"idle"}}))
    .unwrap()
}
#[test]
fn room_comments_require_a_fresh_visible_idle_presenter() {
    for mode in ["scene", "native"] {
        let mut s = room(mode);
        assert_eq!(s.selection_revision(), Some(5));
        s.mix["question_input"]["ticket"] = 7.into();
        assert!(s.selection_revision().is_none());
        s.mix["question_input"]["ticket"] = 0.into();
        for phase in [
            "thinking",
            "synthesizing",
            "speaking",
            "approved",
            "awaiting_review",
        ] {
            s.cue["state"] = phase.into();
            assert!(s.selection_revision().is_none());
        }
        s.cue["state"] = "finished".into();
        assert_eq!(s.selection_revision(), Some(5));
        s.received -= Duration::from_secs(4);
        assert!(s.selection_revision().is_none());
    }
    assert!(room("external").selection_revision().is_none());
}

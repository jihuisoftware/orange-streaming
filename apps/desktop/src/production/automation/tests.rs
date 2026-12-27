use super::*;
#[test]
fn approval_is_bound_to_a_live_countdown_but_survives_progress() {
    let panel = Panel {
        layer: Some(Source::Countdown(3, 30)),
        ..Default::default()
    };
    let mut s = json!({"session_id":"seen","source":"publishing",
        "standby":{"active":false,"pending":false,"revision":7},
        "scene":{"version":4,"pending":false,"media_pending":false,
            "countdowns":[{"layer":3,"seconds":30,"remaining_ms":15000}],
            "preload":{"id":"slot","expected":4,"gate":7,"remaining_ms":12000,"ready":true}}});
    let plan = |s: &Value| panel.plan(s, "slot", Transition::default());
    let frozen = plan(&s).unwrap();
    assert_eq!(
        frozen.request.trigger,
        Trigger::Countdown {
            timer_revision: 0,
            layer: 3,
            seconds: 30
        }
    );
    s["scene"]["countdowns"][0]["remaining_ms"] = 1100.into();
    assert!(plan(&s) == Some(frozen.clone()));
    let mut changed = s.clone();
    changed["scene"]["timers"] = json!({"revision":1,"pending":true});
    assert!(plan(&changed).is_none());
    changed["scene"]["timers"]["pending"] = false.into();
    assert!(plan(&changed) != Some(frozen));
    for (field, value) in [("seconds", 20), ("layer", 2), ("remaining_ms", 0)] {
        let mut changed = s.clone();
        changed["scene"]["countdowns"][0][field] = value.into();
        assert!(plan(&changed).is_none());
    }
    s["scene"]["countdowns"] = Value::Null;
    assert!(plan(&s).is_none());
}

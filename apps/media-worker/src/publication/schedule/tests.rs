use super::*;
fn scene() -> Value {
    json!({"source":"publishing","mode":"scene","scene":{"version":2,"pending":false,"media_revision":0,"media_pending":false},
        "standby":{"active":false,"revision":5,"pending":false},"mix":{"version":2,"applied_version":2},
        "recording":{"run":7,"state":"recording"}})
}
fn plan(source: Option<&Value>) -> Pending {
    let target = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 60;
    let at = Trigger::AtTime {
        unix_seconds: target,
        offset_minutes: 0,
    };
    Pending {
        deadline: Deadline::arm(at).unwrap().unwrap(),
        context: source.and_then(Context::read),
        event: Event {
            revision: 1,
            phase: Phase::Armed,
            action: if source.is_some() {
                Action::Enable
            } else {
                Action::Stop
            },
            numbers: vec![2],
            at,
            applied_unix_ms: None,
        },
    }
}
#[test]
fn a_timed_selection_never_combines_additions_and_removals() {
    assert_eq!(
        delta(&[true, false], &[true, true]),
        Ok((Action::Enable, vec![2]))
    );
    assert_eq!(
        delta(&[true, true], &[false, true]),
        Ok((Action::Stop, vec![1]))
    );
    assert!(delta(&[true, false], &[false, true]).is_err());
    assert!(delta(&[false], &[false]).is_err());
    assert!(delta(&[false; 17], &[true; 17]).is_err());
}
#[test]
fn start_is_bound_to_current_media_overlay_mix_and_recorder() {
    let s = scene();
    let p = plan(Some(&s));
    assert_eq!(p.decision(Some(&s)), None);
    for (part, key, value) in [
        ("scene", "version", json!(3)),
        ("mix", "version", json!(4)),
        ("recording", "run", json!(9)),
        ("recording", "state", json!("paused")),
        ("standby", "active", json!(true)),
        ("scene", "capture_issues", json!({"3":"missing"})),
        ("scene", "texts", json!({"revision":1})),
        ("scene", "layer_mix", json!({"pending":true})),
        ("scene", "slideshows", json!({"revision":1})),
        ("programme", "encoder_health", json!([{"recovering":true}])),
    ] {
        let mut state = s.clone();
        state[part][key] = value;
        assert_eq!(p.decision(Some(&state)), Some((Phase::Changed, None)));
    }
}
#[test]
fn overdue_start_is_cancelled_but_overdue_stop_only_removes_targets() {
    let s = scene();
    let mut start = plan(Some(&s));
    let mut stop = plan(None);
    assert!(stop.decision(None).is_none());
    start.deadline.expire();
    stop.deadline.expire();
    assert_eq!(start.decision(Some(&s)), Some((Phase::Missed, None)));
    assert_eq!(stop.decision(None), Some((Phase::SafeStop, None)));
    assert_eq!(stop.update(vec![false, true, true]), [false, false, true]);
}

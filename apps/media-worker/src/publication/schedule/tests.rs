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
        cutoff: None,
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
            paired_at: None,
        },
    }
}
#[test]
fn one_reservation_per_destination_and_explicit_termination_of_a_live_window() {
    let mut opening = plan(Some(&scene()));
    let start = opening.event.at;
    let end = Trigger::AtTime {
        unix_seconds: start.target_ms().unwrap() / 1000 + 90,
        offset_minutes: 480,
    };
    assert!(windows::cutoff(Action::Stop, start, Some(end)).is_err());
    assert!(windows::cutoff(Action::Enable, start, Some(start)).is_err());
    assert!(windows::cutoff(Action::Enable, end, Some(start)).is_err());
    opening.cutoff = windows::cutoff(Action::Enable, start, Some(end)).unwrap();
    opening.event.paired_at = Some(end);
    assert!(opening.event.valid());
    let stop = opening.into_stop().unwrap();
    assert!(stop.event.valid() && stop.event.window_stop());
    assert_eq!(stop.event.at, end);
    assert_eq!(stop.event.paired_at, Some(start));
    assert!(stop.context.is_none() && stop.cutoff.is_none());
    assert_eq!(stop.update(vec![true, true]), [true, false]);
    assert!(!stop.cancelled_by(&[false, true]));
    assert!(stop.cancelled_by(&[true, false]));
    let mut other = plan(Some(&scene()));
    other.event.revision = 2;
    other.event.numbers = vec![1];
    let state = State {
        revision: 3,
        pending: vec![stop, other],
        last: None,
    };
    assert!(state.reserved(&[2, 3]));
    assert!(!state.reserved(&[3]));
    assert!(state.find(None, false).is_err());
    assert!(state.find(Some(1), false).is_err());
    assert_eq!(state.find(Some(1), true), Ok(0));
    assert_eq!(state.find(Some(2), false), Ok(1));
    assert!(state.find(Some(2), true).is_err());
    assert_eq!(state.schedules()[0]["event"]["revision"], 2);
}
#[test]
fn edit_a_future_cutoff_without_replacing_the_start_permit_or_consuming_the_stop() {
    let mut opening = plan(Some(&scene()));
    let start = opening.event.at;
    let at = |delta| Trigger::AtTime {
        unix_seconds: start.target_ms().unwrap() / 1000 + delta,
        offset_minutes: 0,
    };
    let original = at(80);
    let replacement = at(120);
    assert!(opening.retime(original, replacement).is_err());
    opening.cutoff = windows::cutoff(Action::Enable, start, Some(original)).unwrap();
    opening.event.paired_at = Some(original);
    for wrong in [start, original, at(86400), Trigger::After { seconds: 12 }] {
        assert!(opening.retime(original, wrong).is_err());
        assert_eq!(opening.event.window(), Some((start, original)));
    }
    let receipt = opening.retime(original, replacement).unwrap();
    assert!(receipt.valid() && receipt.description().contains("停推"));
    assert_eq!(receipt.window(), Some((start, replacement)));
    assert!(matches!(receipt.phase,Phase::Retimed{previous,..} if previous==original));
    assert_eq!(opening.event.phase, Phase::Armed);
    assert_eq!(opening.decision(Some(&scene())), None);
    assert!(opening.retime(original, at(90)).is_err());
    let mut changed = scene();
    changed["mix"]["version"] = json!(3);
    assert_eq!(
        opening.decision(Some(&changed)),
        Some((Phase::Changed, None))
    );
    opening.deadline.expire();
    assert!(opening.retime(replacement, at(100)).is_err());
    let mut stop = opening.into_stop().unwrap();
    assert_eq!(stop.event.at, replacement);
    assert!(stop.event.window_stop());
    stop.deadline.expire();
    assert!(stop.retime(replacement, at(20)).is_err());
    assert_eq!(stop.decision(None), Some((Phase::SafeStop, None)));
}

#[test]
fn retimed_live_group_cannot_revive_a_manually_stopped_member() {
    let mut stop = plan(None);
    let old = stop.event.at;
    let start = Trigger::AtTime {
        unix_seconds: old.target_ms().unwrap() / 1000 - 90,
        offset_minutes: 0,
    };
    let end = Trigger::AtTime {
        unix_seconds: old.target_ms().unwrap() / 1000 + 60,
        offset_minutes: 0,
    };
    stop.event.paired_at = Some(start);
    stop.event.numbers = vec![1, 2];
    let mut receipt = stop.retime(old, end).unwrap();
    assert!(receipt.valid());
    assert_eq!(stop.update(vec![false, true, true]), [false, false, true]);
    assert!(stop.retime(old, end).is_err());
    receipt.phase = Phase::Retimed {
        previous: old,
        changed_unix_ms: old.target_ms().unwrap(),
    };
    assert!(!receipt.valid());
    assert!(stop.retime(end, old).unwrap().valid());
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

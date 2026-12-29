use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn timed() -> Request {
    let mut q = finish_list(2);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    q.start_at = Some(Trigger::AtTime {
        unix_seconds: now + 60,
        offset_minutes: 480,
    });
    q
}

#[test]
fn scheduled_start_never_accepts_other_trigger_kinds_or_a_past_instant() {
    for trigger in [
        Trigger::After { seconds: 8 },
        Trigger::AtTime {
            unix_seconds: 1,
            offset_minutes: 0,
        },
        Trigger::AtTime {
            unix_seconds: u64::MAX,
            offset_minutes: 0,
        },
    ] {
        let mut req = timed();
        req.start_at = Some(trigger);
        assert!(req.validate(None).is_err());
        assert!(current().start_playlist(req).is_err());
    }
    let mut q = list(1, 0);
    q.validate(None).unwrap();
    let s = current();
    s.start_playlist(q).unwrap();
    assert!(snapshot(&s)["event"].get("start").is_none());
}

#[test]
fn first_visit_waits_for_clock_and_does_not_repeat_the_deadline() {
    let s = current();
    let mut q = timed();
    q.validate(None).unwrap();
    let run = s.start_playlist(q).unwrap();
    loaded(&s);
    let view = snapshot(&s);
    assert_eq!(view["event"]["phase"], "ready");
    assert!(view["remaining_ms"].as_u64().unwrap() > 1000);
    assert!(tick(&s, 120 * 48000).is_none());
    assert!(
        s.control_playlist(run, revision(&s), Operation::Pause, Some(4))
            .is_err()
    );
    let old = revision(&s);
    s.control_playlist(run, old, Operation::KeepLive, Some(4))
        .unwrap();
    assert!(
        s.control_playlist(run, old, Operation::Next, Some(4))
            .is_err()
    );
    s.control_playlist(run, revision(&s), Operation::Next, Some(4))
        .unwrap();
    let at = 121 * 48000;
    let first = tick(&s, at).unwrap();
    let receipt: Event = serde_json::from_value(snapshot(&s)["event"].clone()).unwrap();
    assert!(receipt.valid());
    let start = receipt.start.unwrap();
    assert!(start.early && start.fired_unix_ms.unwrap() < start.at.target_ms().unwrap());
    assert!(receipt.description().contains("手动提前"));
    assert!(s.published(&first.scene, at).is_some());
    assert!(snapshot(&s)["event"].get("start").is_none());
    for (n, scene) in [(1, 3), (2, 2), (3, 3)] {
        loaded(&s);
        assert!(tick(&s, at + n * 48000 - 1).is_none());
        apply(&s, at + n * 48000, scene);
    }
    assert_eq!(snapshot(&s)["event"]["phase"], "complete");
    assert!(!s.state.lock().unwrap().playlist.stopping());
}

#[test]
fn missed_start_revokes_shutdown_and_discards_a_late_loader() {
    let s = current();
    let run = s.start_playlist(timed()).unwrap();
    let job = s.job().unwrap();
    let prepared = prepare(&s, &job);
    s.state
        .lock()
        .unwrap()
        .playlist
        .active
        .as_mut()
        .unwrap()
        .launch
        .as_mut()
        .unwrap()
        .expire();
    assert!(tick(&s, 3840).is_none());
    s.install(&job, Some(4), Some(prepared));
    let view = snapshot(&s);
    assert_eq!(view["active"], false);
    assert_eq!(view["event"]["phase"], "missed");
    let event: Event = serde_json::from_value(view["event"].clone()).unwrap();
    assert!(event.valid());
    assert!(!event.description().contains("后下播"));
    assert!(
        !Event {
            start: None,
            ..event
        }
        .valid()
    );
    assert!(
        s.control_playlist(run, revision(&s), Operation::Next, Some(4))
            .is_err()
    );
    assert!(tick(&s, 999999).is_none());
    let next = list(1, revision(&s));
    s.start_playlist(next).unwrap();
    loaded(&s);
    apply(&s, 1000000, 2);
}

#[test]
fn standby_has_priority_over_a_queued_early_start() {
    let s = current();
    let run = s.start_playlist(timed()).unwrap();
    loaded(&s);
    s.control_playlist(run, revision(&s), Operation::Next, Some(4))
        .unwrap();
    assert!(!s.advance_auto(3840, None, 0));
    assert_eq!(snapshot(&s)["event"]["phase"], "covered");
    assert!(tick(&s, 5760).is_none());
    assert!(!s.state.lock().unwrap().playlist.busy());
}

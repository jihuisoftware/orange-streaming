use super::*;
use crate::recording::Recorder;
use orange_program::{end_timer::start::Edit, scene::automation::Trigger};
use std::time::{SystemTime, UNIX_EPOCH};

fn clock(seconds: u64) -> Trigger {
    Trigger::AtTime {
        unix_seconds: seconds,
        offset_minutes: 0,
    }
}
fn window() -> Window {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    Window {
        start: clock(now + 30),
        end: clock(now + 90),
    }
}

#[test]
fn recording_window_refuses_backwards_missing_and_non_clock_boundaries() {
    let w = window();
    assert!(w.valid());
    let start = w.start.target_ms().unwrap();
    assert!(w.admits(start));
    assert!(!w.admits(start - 1) && !w.admits(start + 2001));
    let short = Window {
        end: clock(start / 1000 + 1),
        ..w
    };
    assert!(!short.admits(start + 1000));
    for bad in [
        Window {
            start: w.end,
            end: w.start,
        },
        Window { start: w.end, ..w },
        Window {
            start: Trigger::After { seconds: 1 },
            ..w
        },
        Window {
            end: clock(start / 1000 + 86400),
            ..w
        },
        Window {
            start: clock(1),
            ..w
        },
    ] {
        assert!(Clocks::arm(bad, 1).is_err());
    }
    let mut clocks = Clocks::arm(w, 1).unwrap();
    assert_eq!(clocks.start(), Ok(None));
    clocks.begin.expire();
    assert_eq!(clocks.start(), Err(Skip::Missed));
}

#[test]
fn recording_window_rejects_late_open_and_stops_even_after_a_clock_jump() {
    let dir = tempfile::tempdir().unwrap();
    let recording = serde_json::from_value(
        serde_json::json!({"directory":dir.path(),"canvas":"landscape","segment_seconds":60}),
    )
    .unwrap();
    let w = window();
    let recorder = Recorder::default();
    let request = Edit::Window {
        expected: 0,
        after_run: 0,
        window: w,
        recording,
        canonical: dir.path().canonicalize().unwrap(),
    };
    assert_eq!(recorder.edit_start(request.clone()), Ok(1));
    assert_eq!(recorder.start_snapshot().1.pending, Some(w));
    assert!(recorder.edit_start(request).is_err());
    recorder.start_due();
    assert!(recorder.status().is_null());
    recorder.edit_start(Edit::Cancel { expected: 1 }).unwrap();
    recorder.start_due();
    assert!(recorder.status().is_null());
    let mut limit = Clocks::arm(w, 1).unwrap().stop;
    assert_eq!(limit.due(), None);
    limit.end.expire();
    assert_eq!(limit.due(), Some(Close::ClockGuard));
    let mut limit = Clocks::arm(w, 1).unwrap().stop;
    limit.limit = Instant::now();
    assert_eq!(limit.due(), Some(Close::Deadline));
}

#[test]
fn expired_window_keeps_its_reason_when_an_operator_stop_arrives_before_wakeup() {
    let dir = tempfile::tempdir().unwrap();
    let recording = serde_json::from_value(
        serde_json::json!({"directory":dir.path(),"canvas":"landscape","segment_seconds":60}),
    )
    .unwrap();
    let recorder = Recorder::default();
    let mut limit = Clocks::arm(window(), 1).unwrap().stop;
    limit.limit = Instant::now();
    recorder
        .start_inner(recording, Some(0), None, Some(limit))
        .unwrap();
    recorder.stop_if(Some(1)).unwrap();
    let status = recorder.control_status(true);
    assert_eq!(status["window_closed"], "deadline");
    assert_eq!(status["timer_elapsed"], true);
    assert!(recorder.finish());
}

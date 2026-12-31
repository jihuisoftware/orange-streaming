use super::super::tests::example;
use super::*;
use crate::{canvas::Canvas, output::Platform, viewing::Tracks};

fn output() -> Output {
    Output {
        slot: 1,
        canvas: Some(Canvas::Landscape),
        platform: Platform::Custom,
        state: State::Sending,
        connection: 8,
        age_ms: Some(12),
        retries: 0,
        skipped: 0,
        kbps: None,
        fps: None,
        tracks: Some(Tracks {
            elapsed_ms: 12000,
            audio_age_ms: Some(12),
            video_age_ms: Some(2999),
        }),
    }
}
fn silence() -> Alert {
    Alert {
        signal: Signal::Silence {
            bus: silence::Bus::Stream,
        },
        incident: 2,
        revision: 5,
        elapsed_ms: 3300,
        acknowledged: false,
    }
}
#[test]
fn room_monitor_ages_each_track_and_rejects_unrelated_or_inconsistent_clocks() {
    let mut r = example();
    let mut d = output();
    assert_eq!(d.track_gap(1), None);
    assert_eq!(d.track_gap(2), Some(Gap::Video));
    assert_eq!(d.track_gap(u64::MAX), Some(Gap::Both));
    d.tracks = Some(Tracks {
        elapsed_ms: 2999,
        audio_age_ms: None,
        video_age_ms: Some(12),
    });
    assert_eq!(d.track_gap(1), None);
    assert_eq!(d.track_gap(2), Some(Gap::Audio));
    r.outputs.push(d);
    assert!(r.matches(1, "test"));
    r.outputs[0].age_ms = Some(2999);
    assert!(!r.matches(1, "test"));
    d.state = State::Disabled;
    assert_eq!(d.track_gap(4000), None);
    r.outputs[0] = d;
    assert!(!r.matches(1, "test"));
    r.outputs[0].tracks = None;
    assert!(r.matches(1, "test"));
}

#[test]
fn room_monitor_scopes_incidents_to_live_lanes_and_watch_revisions() {
    let mut r = example();
    let a = silence();
    let b = Alert {
        signal: Signal::Picture {
            output: watch::Output::Portrait,
            black: true,
        },
        ..a
    };
    let c = Alert {
        signal: Signal::Silence {
            bus: silence::Bus::Recording,
        },
        ..a
    };
    r.alerts = Some(vec![a, b, c]);
    assert_eq!(r.current_alerts(0).collect::<Vec<_>>(), [c]);
    r.outputs.push(output());
    assert_eq!(r.current_alerts(0).collect::<Vec<_>>(), [a, c]);
    r.recording = Recording::Paused;
    assert_eq!(r.current_alerts(0).collect::<Vec<_>>(), [a]);
    assert!(r.current_alerts(3001).next().is_none());
    r.outputs[0].canvas = Some(Canvas::Portrait);
    assert_eq!(r.current_alerts(0).collect::<Vec<_>>(), [a, b]);
    r.gate.as_mut().unwrap().pending = true;
    assert!(r.current_alerts(0).next().is_none());
    assert!(a.matches(Alert {
        elapsed_ms: 5000,
        ..a
    }));
    for changed in [
        b,
        c,
        Alert { revision: 6, ..a },
        Alert { incident: 3, ..a },
        Alert {
            acknowledged: true,
            ..a
        },
    ] {
        assert!(!a.matches(changed));
    }
    r.alerts = Some(vec![
        b,
        Alert {
            signal: Signal::Picture {
                output: watch::Output::Portrait,
                black: false,
            },
            ..b
        },
    ]);
    assert!(!r.matches(1, "test"));
    r.alerts = Some(vec![Alert { incident: 0, ..a }]);
    assert!(!r.matches(1, "test"));
    r.alerts = Some(vec![a; 6]);
    assert!(!r.matches(1, "test"));
}

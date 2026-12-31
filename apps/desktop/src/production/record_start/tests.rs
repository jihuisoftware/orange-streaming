use super::*;

#[test]
fn recording_window_rechecks_both_endpoints_before_confirmation() {
    use orange_program::scene::automation::Trigger;
    let dir = tempfile::tempdir().unwrap();
    let recording = serde_json::from_value(serde_json::json!({"directory":dir.path(),
        "canvas":"landscape","segment_seconds":30}))
    .unwrap();
    let at = chrono::Utc::now().timestamp() as u64;
    let clock = |offset| Trigger::AtTime {
        unix_seconds: at + offset,
        offset_minutes: 0,
    };
    let window = Window {
        start: clock(30),
        end: clock(60),
    };
    let choice = Choice {
        session: "local".into(),
        run: 0,
        revision: 0,
        recording,
        timing: Timing::Window(window),
    };
    let mut panel = Panel::default();
    panel.probe(Default::default(), choice.clone());
    panel.wait();
    assert!(matches!(panel.confirmed(&choice),Some(Edit::Window{window:w,..}) if w==window));
    for timing in [
        Timing::Delay(30),
        Timing::Window(Window {
            start: clock(31),
            ..window
        }),
        Timing::Window(Window {
            end: clock(61),
            ..window
        }),
    ] {
        let mut changed = choice.clone();
        changed.timing = timing;
        assert!(panel.confirmed(&changed).is_none());
    }
}

#[test]
fn scheduled_recording_review_is_bound_to_the_exact_session_run_and_settings() {
    let dir = tempfile::tempdir().unwrap();
    let recording: Recording = serde_json::from_value(serde_json::json!({"directory":dir.path(),
        "canvas":"portrait","container":"mp4","segment_seconds":300}))
    .unwrap();
    let mut panel = Panel::default();
    let choice = Choice {
        session: "local".into(),
        run: 3,
        revision: 6,
        timing: Timing::Delay(45),
        recording,
    };
    panel.probe(Default::default(), choice.clone());
    panel.wait();
    assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
    assert!(matches!(
        panel.confirmed(&choice),
        Some(Edit::Arm {
            after_run: 3,
            expected: 6,
            seconds: 45,
            ..
        })
    ));
    for field in 0..7 {
        let mut changed = choice.clone();
        match field {
            0 => changed.session = "other".into(),
            1 => changed.run += 1,
            2 => changed.revision += 1,
            3 => changed.timing = Timing::Delay(46),
            4 => changed.recording.clean = true,
            5 => changed.recording.keep_recent = Some(3),
            _ => changed.recording.directory.push("other"),
        }
        assert!(panel.confirmed(&changed).is_none());
    }
    panel.checked.as_mut().unwrap().finished -= Duration::from_secs(31);
    assert!(panel.confirmed(&choice).is_none());
}

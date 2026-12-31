use super::*;
use orange_program::mix::input_mute::{Input, Outcome, Status};
fn status(m: &Mixer) -> Status {
    serde_json::from_value(m.snapshot()["input_mute"].clone()).unwrap()
}

#[test]
fn opening_inputs_keep_only_unlocked_pcm_from_sample_zero() {
    use orange_program::{mix::InputBlock, scene::capture::curtain::Opening};
    for (microphone, system, expected) in [
        (false, false, 450),
        (true, false, 350),
        (false, true, 150),
        (true, true, 50),
    ] {
        let mut opening = Opening::default();
        opening.audio.microphone = microphone;
        opening.audio.system = system;
        let mixer = Mixer::new(None);
        if let Some(input) = opening.mute() {
            mixer.input_mute(Edit::Mute { input }, None).unwrap();
        }
        let mut sources = mixer.open(None);
        let block = |value| InputBlock {
            pcm: [value; 1920],
            queued: 1920,
            consumed: 1920,
            ..Default::default()
        };
        let (effective, _) = sources.lock_inputs::<1920>(0, 0, Levels::default());
        let out = sources
            .router
            .mix(effective, &[[50; 1920]; 3], None, &block(100), &block(300));
        for bus in [out.stream, out.recording, out.monitor] {
            assert_eq!(bus.pcm, [expected; 1920]);
        }
    }
}

#[test]
#[ignore = "synthetic shared microphone and packaged worker, no devices"]
fn timed_microphone_relocks_after_a_stalled_subscriber_without_a_device_reconnect() {
    let worker = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER").unwrap();
    let token = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    // Match the activity held by the packaged studio's worker on macOS.
    #[cfg(target_os = "macos")]
    let _activity = crate::realtime::Activity::start();
    let report = probe::exercise(&format!("{token:032x}"), std::path::Path::new(&worker));
    for (check, expected) in report.checks.iter().zip([25, 30]) {
        assert_eq!(check.fps, expected);
        let mut evidence = serde_json::to_value(check).unwrap();
        evidence["version"] = report.version.clone().into();
        evidence["os"] = report.os.clone().into();
        evidence["arch"] = report.arch.clone().into();
        println!("Signal break evidence {evidence}");
    }
    // Emit both numeric reports even when the first rate failed.
    assert!(report.passed(), "microphone protection check failed");
}

#[test]
fn question_input_locks_both_before_recording_and_ignores_late_cleanup() {
    let mixer = Mixer::new(None);
    let mut sources = mixer.open(None);
    let block = |s: &mut Sources<'_>, sample| s.mix(sample, &[360_i16; 1920]);
    block(&mut sources, 0);
    assert!(mixer.protect_question(|| None).is_err());
    assert!(!status(&mixer).pending);
    let (generation, id) = mixer.protect_question(|| Some(5)).unwrap();
    assert_eq!(generation, 5);
    assert!(mixer.protect_question(|| panic!()).is_err());
    let guard =
        || serde_json::from_value::<Question>(mixer.snapshot()["question_input"].clone()).unwrap();
    assert!(!guard().confirmed(id, status(&mixer)));
    let out = block(&mut sources, 1920);
    assert_eq!(out.stream.pcm, [360; 1920]);
    assert_eq!(guard().sample_48k, Some(1920));
    assert!(guard().confirmed(id, status(&mixer)));
    let unlock = |revision, through_48k| Edit::Release {
        input: Input::Microphone,
        revision,
        mix: 0,
        gate: 0,
        through_48k,
    };
    assert_eq!(
        mixer.input_mute(unlock(1, 3840), Some(0)),
        Err("question input busy")
    );
    assert!(mixer.finish_question(id));
    assert!(!mixer.finish_question(id));
    assert!(status(&mixer).locks().holds(Input::Both));
    mixer.input_mute(unlock(1, 3840), Some(0)).unwrap();
    let (_, next) = mixer.protect_question(|| Some(6)).unwrap();
    assert!(!mixer.finish_question(id));
    block(&mut sources, 3840);
    assert!(!guard().confirmed(id, status(&mixer)));
    assert!(guard().confirmed(next, status(&mixer)));
    mixer
        .state
        .lock()
        .unwrap()
        .mutes
        .question
        .as_mut()
        .unwrap()
        .since = Instant::now() - Duration::from_secs(46);
    assert_eq!(guard(), Question::default());
    assert!(status(&mixer).locks().holds(Input::Both));
    mixer.input_mute(unlock(2, 5760), Some(0)).unwrap();
}
#[test]
fn timed_mic_requires_the_active_instance_and_cannot_bypass_a_voice_question() {
    use orange_program::mix::input_mute::TimedMicrophone;
    let mixer = Mixer::new(None);
    let mut sources = mixer.open(None);
    mixer
        .input_mute(Edit::Mute { input: Input::Both }, None)
        .unwrap();
    sources.mix(0, &[0_i16; 1600]);
    let edit = Edit::TimedMicrophone(TimedMicrophone {
        seconds: 15,
        revision: 1,
        mix: 0,
        gate: 0,
        through_48k: 1600,
        capture: Capture {
            instance: 5,
            reconnects: 2,
            signal_breaks: 0,
        },
    });
    assert_eq!(mixer.input_mute(edit, Some(0)), Err("input mute changed"));
    {
        let mut s = mixer.state.lock().unwrap();
        s.mic = serde_json::json!({"active":true,"instance":5,"reconnects":1});
    }
    assert!(mixer.input_mute(edit, Some(0)).is_err());
    mixer.state.lock().unwrap().mic["reconnects"] = 2.into();
    mixer.input_mute(edit, Some(0)).unwrap();
    // The protected question preempts the uncommitted temporary release.
    let (_, ticket) = mixer.protect_question(|| Some(9)).unwrap();
    assert_eq!(mixer.input_mute(edit, Some(0)), Err("question input busy"));
    sources.mix(1600, &[0_i16; 1600]);
    let current = status(&mixer);
    assert!(current.locks().holds(Input::Both));
    assert!(
        mixer
            .state
            .lock()
            .unwrap()
            .mutes
            .question()
            .confirmed(ticket, current)
    );
    assert!(mixer.finish_question(ticket));
    assert!(mixer.snapshot()["microphone_timer"]["remaining_ms"].is_null());
}

#[test]
fn question_input_does_not_confirm_an_already_in_flight_block() {
    let mixer = Mixer::new(None);
    let mut s = mixer.open(None);
    mixer
        .input_mute(Edit::Mute { input: Input::Both }, None)
        .unwrap();
    s.lock_inputs::<1600>(0, 0, Levels::default());
    let (_, ticket) = mixer.protect_question(|| Some(0)).unwrap();
    let mut state = mixer.state.lock().unwrap();
    state.mutes.finish(1600);
    assert_eq!(state.mutes.question().sample_48k, None);
    drop(state);
    s.mix(1600, &[0; 1600]);
    let reading = status(&mixer);
    assert!(
        mixer
            .state
            .lock()
            .unwrap()
            .mutes
            .question()
            .confirmed(ticket, reading)
    );
}
#[test]
fn input_mute_lasts_through_fader_edits_and_cancels_racing_releases() {
    let mixer = Mixer::new(None);
    let mut sources = mixer.open(None);
    let gates = crate::standby::Standby::default();
    let mut step = |n: u64, covered: bool| {
        sources.begin();
        if covered {
            sources.silence();
        } else {
            sources.input_release_gate(&gates, gates.frame());
        }
        let out = sources.mix_scene(n * 1600, &[[1024; 1600]; 3], &[256; 1600]);
        assert_eq!(out.monitor.pcm, [if covered { 0 } else { 1280 }; 1600]);
        assert_eq!(out.recording.pcm, out.stream.pcm);
        status(&mixer)
    };
    mixer
        .input_mute(Edit::Mute { input: Input::Both }, None)
        .unwrap();
    assert!(status(&mixer).pending);
    let s = step(0, false);
    assert!(s.locks().holds(Input::Both));
    let release = |s: Status, mix| Edit::Release {
        input: Input::Microphone,
        revision: s.revision(),
        mix,
        gate: 0,
        through_48k: s.through_48k,
    };
    mixer.input_mute(release(s, 0), Some(0)).unwrap();
    let mut levels = Levels::default();
    levels.system.percent = 55;
    mixer.set(0, levels).unwrap();
    let s = step(1, false);
    assert_eq!(s.last.unwrap().outcome, Outcome::Cancelled);
    assert!(s.locks().holds(Input::Both));
    mixer.input_mute(release(s, 1), Some(0)).unwrap();
    let s = step(2, true);
    assert_eq!(s.last.unwrap().outcome, Outcome::Cancelled);
    mixer.input_mute(release(s, 1), Some(0)).unwrap();
    mixer.state.lock().unwrap().mutes.release = Some(Instant::now() - Duration::from_secs(4));
    let s = step(3, false);
    assert_eq!(s.last.unwrap().outcome, Outcome::Cancelled);
    mixer.input_mute(release(s, 1), Some(0)).unwrap();
    let s = step(4, false);
    assert_eq!(s.last.unwrap().outcome, Outcome::Released);
    assert!(!s.locks().microphone && s.locks().system);
    assert_eq!(mixer.snapshot()["levels"]["system"]["percent"], 55);
}

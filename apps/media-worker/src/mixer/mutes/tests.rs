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
    check_relock::<1920>();
    check_relock::<1600>();
}

fn check_relock<const N: usize>() {
    use orange_program::mix::input_mute::TimedMicrophone;
    use std::time::{SystemTime, UNIX_EPOCH};
    let scope = orange_capture::Scope::new(
        &format!(
            "{:032x}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ),
        std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
            .unwrap()
            .into(),
    );
    let mixer = Mixer::new(None);
    let mut sources = mixer.open(None);
    sources.mic = Some(Ok(orange_capture::audio::Track::probe(&scope).unwrap()));
    let standby = crate::standby::Standby::default();
    let step = |sources: &mut Sources<'_>| {
        let sample = status(&mixer).through_48k;
        sources.begin();
        sources.input_release_gate(&standby, standby.frame());
        let out = sources.mix_scene(sample, &[[125; N]; 3], &[0; N]);
        [out.stream, out.recording, out.monitor].map(|bus| {
            (
                *bus.pcm.iter().min().unwrap(),
                *bus.pcm.iter().max().unwrap(),
            )
        })
    };
    let lock = Edit::Mute {
        input: Input::Microphone,
    };
    mixer.input_mute(lock, None).unwrap();
    let fps = 48000 / N;
    let wait = Duration::from_secs_f64(N as f64 / 48000.);
    let report = |stage: &str, sources: &Sources<'_>| {
        let h = sources.mic.as_ref().unwrap().as_ref().unwrap().health();
        eprintln!(
            "Mic check {fps} {stage} {} {} {} {} {} {} {}",
            u8::from(h.active),
            h.buffered_ms,
            h.signal_breaks,
            h.reconnects,
            h.gaps,
            h.dropped,
            h.recovery_dropped
        );
        h
    };
    report("opening", &sources);
    let deadline = Instant::now() + Duration::from_secs(5);
    let prior = loop {
        assert_eq!(step(&mut sources), [(125, 125); 3]);
        if let Some(capture) = Capture::current(&mixer.snapshot()["microphone"]) {
            break capture;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(wait);
    };
    let release = |capture| {
        let s = status(&mixer);
        Edit::TimedMicrophone(TimedMicrophone {
            capture,
            seconds: 15,
            gate: 0,
            mix: 0,
            revision: s.revision(),
            through_48k: s.through_48k,
        })
    };
    report("ready", &sources);
    mixer.input_mute(release(prior), Some(0)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let peaks = step(&mut sources);
        assert_eq!(
            status(&mixer).last.unwrap().outcome,
            Outcome::Timed { seconds: 15 }
        );
        if peaks.into_iter().all(|(_, high)| high > 500) {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(wait);
    }
    let before = report("voiced", &sources);
    // Leave the producer running. Stop only this reader until its bounded
    // queue has actually lost samples, without advancing the programme.
    let deadline = Instant::now() + Duration::from_secs(3);
    while sources
        .mic
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .health()
        .signal_breaks
        == prior.signal_breaks
    {
        assert!(
            Instant::now() < deadline,
            "subscriber did not report pressure"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let cut = status(&mixer).through_48k;
    report("stalled", &sources);
    let resumed = Instant::now();
    let protected = step(&mut sources);
    let recovered = report("resumed", &sources);
    assert_eq!(protected, [(125, 125); 3]);
    let event = status(&mixer).last.unwrap();
    assert_eq!(event.outcome, Outcome::Relocked);
    assert_eq!(event.sample_48k, cut);
    assert!(event.locks.microphone && !event.locks.system);
    let trimmed = recovered.recovery_dropped - before.recovery_dropped;
    assert!(trimmed > 0 && recovered.dropped - before.dropped > trimmed);
    // Keep an absolute cadence as the programme does. Mixer time should
    // not accumulate as extra sleep after every block.
    for tick in 1..=8 {
        std::thread::sleep((resumed + wait * tick).saturating_duration_since(Instant::now()));
        assert_eq!(step(&mut sources), [(125, 125); 3]);
    }
    report("protected", &sources);
    let after = Capture::current(&mixer.snapshot()["microphone"]).unwrap();
    assert_eq!(
        (prior.instance, prior.reconnects),
        (after.instance, after.reconnects)
    );
    assert_eq!(after.signal_breaks - prior.signal_breaks, 1);
    assert_eq!(
        mixer.input_mute(release(prior), Some(0)),
        Err("input mute changed")
    );
    report("rejected", &sources);
    mixer.input_mute(release(after), Some(0)).unwrap();
    assert_eq!(step(&mut sources), [(125, 125); 3]);
    assert_eq!(
        status(&mixer).last.unwrap().outcome,
        Outcome::Timed { seconds: 15 }
    );
    report("rearmed", &sources);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        std::thread::sleep(wait);
        let peaks = step(&mut sources);
        assert_eq!(
            status(&mixer).last.unwrap().outcome,
            Outcome::Timed { seconds: 15 }
        );
        assert!(Instant::now() < deadline, "microphone did not resume");
        if peaks.into_iter().all(|(_, high)| high > 500) {
            break;
        }
    }
    let returned = report("returned", &sources);
    assert_eq!(returned.signal_breaks, after.signal_breaks);
    assert_eq!(returned.reconnects, prior.reconnects);
    assert_eq!(returned.instance, Some(prior.instance));
    drop(sources);
    scope
        .wait_audio_probe_released(Duration::from_secs(5))
        .unwrap();
    println!(
        "Signal break evidence {}",
        serde_json::json!({
            "fps":fps, "arch":std::env::consts::ARCH, "os":std::env::consts::OS,
            "version":env!("CARGO_PKG_VERSION"), "voice_returned":true,
            "recovery_dropped":trimmed, "dropped":recovered.dropped-before.dropped,
            "same_connection":true,"cut_48k":cut,"new_breaks":after.signal_breaks-prior.signal_breaks,
            "relocked":true,"stale_rejected":true,"confirmed_again":true,
            "background_peaks":protected.map(|(_,peak)|peak),"protected_blocks":9
        })
    );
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

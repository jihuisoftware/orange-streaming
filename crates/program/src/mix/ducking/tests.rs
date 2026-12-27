use super::*;
use crate::mix::{InputBlock, Levels, Router, SceneMix};
use serde_json::json;

fn on() -> Levels {
    Levels {
        duck_background: true,
        ..Default::default()
    }
}

#[test]
fn original_wire_shape_and_custom_limits() {
    let original = serde_json::to_value(on()).unwrap();
    assert_eq!(original["duck_background"], true);
    assert!(original.get("ducking").is_none());
    let mut l: Levels = serde_json::from_value(original.clone()).unwrap();
    assert_eq!(l.ducking, Ducking::default());
    assert_eq!(serde_json::to_value(l).unwrap(), original);
    l.ducking = Ducking {
        trigger: DuckTrigger::Presenter,
        target: DuckTarget::Both,
        threshold_db: -60,
        floor_percent: 0,
        attack_ms: 500,
        hold_ms: 2000,
        release_ms: 3000,
    };
    assert!(l.valid());
    let wire = serde_json::to_value(l).unwrap();
    assert_eq!(wire["ducking"]["target"], "both");
    assert_eq!(serde_json::from_value::<Levels>(wire.clone()).unwrap(), l);
    for (field, bad) in [
        ("threshold_db", [-61, -5]),
        ("floor_percent", [96, 100]),
        ("attack_ms", [4, 501]),
        ("hold_ms", [9, 2001]),
        ("release_ms", [19, 3001]),
    ] {
        for v in bad {
            let mut copy = wire.clone();
            copy["duck_background"] = json!(false);
            copy["ducking"][field] = json!(v);
            assert!(!serde_json::from_value::<Levels>(copy).unwrap().valid());
        }
        let mut missing = wire.clone();
        missing["ducking"].as_object_mut().unwrap().remove(field);
        assert!(serde_json::from_value::<Levels>(missing).is_err());
    }
    for field in ["trigger", "target", "extra"] {
        let mut copy = wire.clone();
        copy["ducking"][field] = json!("auto");
        assert!(serde_json::from_value::<Levels>(copy).is_err());
    }
}

#[test]
fn old_detector_and_ramps_are_sample_exact_at_the_boundary() {
    let mut mix = SceneMix::default();
    let mut render = |peak| {
        mix.render(on(), &[25600; 480], &[peak; 480], &[0; 480], &[0; 480])
            .0
    };
    assert_eq!(render(511), [26111; 480]);
    let speech = render(512);
    assert_eq!(speech[478], 26112);
    assert_eq!(speech[479], 26102);
    for i in 1..=65 {
        for (j, s) in render(0).iter().enumerate() {
            let n = (i - 1) * 480 + j + 2;
            let dip = if n <= 11520 {
                (10 * n).min(19200)
            } else {
                19200usize.saturating_sub(n - 11520)
            };
            assert_eq!(usize::try_from(*s).unwrap(), 25600 - dip);
        }
    }
}

#[test]
fn detector_uses_post_fader_energy_and_separate_sources() {
    let check = |trigger, voice, mic, percent| {
        let mut l = on();
        l.ducking = Ducking {
            trigger,
            threshold_db: -20,
            floor_percent: 40,
            attack_ms: 10,
            ..Default::default()
        };
        l.microphone.percent = percent;
        SceneMix::default()
            .render(l, &[8000; 960], &[voice; 960], &[mic; 960], &[0; 960])
            .1
            .reduction_percent
    };
    assert_eq!(check(DuckTrigger::Either, 2500, 2500, 100), 0);
    assert_eq!(check(DuckTrigger::Either, 4000, -4000, 100), 60);
    assert_eq!(check(DuckTrigger::Microphone, 9000, 5000, 50), 0);
    assert_eq!(check(DuckTrigger::Microphone, 0, 5000, 75), 60);
    assert_eq!(check(DuckTrigger::Presenter, 0, 9000, 100), 0);
    assert_eq!(check(DuckTrigger::Presenter, 4000, 0, 100), 60);
    let mut mix = SceneMix::default();
    let mut l = on();
    mix.render(l, &[0; 470], &[30000; 470], &[0; 470], &[0; 470]);
    l.ducking.trigger = DuckTrigger::Microphone;
    assert_eq!(
        mix.render(l, &[8000; 960], &[9000; 960], &[0; 960], &[0; 960])
            .0,
        [17000; 960]
    );
}

#[test]
fn ramp_and_detector_do_not_depend_on_callback_size_or_mic_presence() {
    fn track<const N: usize>(mic_muted: bool) -> Vec<i16> {
        let mut mix = SceneMix::default();
        let mut l = on();
        l.microphone.muted = mic_muted;
        l.ducking = Ducking {
            target: DuckTarget::System,
            trigger: DuckTrigger::Presenter,
            threshold_db: -30,
            attack_ms: 33,
            hold_ms: 120,
            release_ms: 167,
            floor_percent: 43,
        };
        (0..48000 / N)
            .flat_map(|i| {
                let role = if i * N < 9600 { 2048 } else { 0 };
                mix.render(l, &[1200; N], &[role; N], &[0; N], &[10000; N])
                    .0
            })
            .collect()
    }
    let reference = track::<480>(false);
    assert_eq!(reference, track::<1600>(true));
    assert_eq!(reference, track::<1920>(false));
    assert_eq!(reference, track::<64>(true));
    assert_eq!(reference[478], 13248);
    let attack_end = 479 + 33 * 48 - 1;
    assert!(reference[attack_end - 1] > 7548);
    assert_eq!(reference[attack_end], 7548);
    assert_eq!(reference[9599 + 120 * 48 - 1], 5500);
    assert_eq!(reference[9599 + 120 * 48 + 167 * 48 - 1], 11200);
}

#[test]
fn separate_targets_survive_live_retuning_and_bypass_without_a_jump() {
    let mut mix = SceneMix::default();
    let mut l = on();
    l.ducking = Ducking {
        target: DuckTarget::Media,
        floor_percent: 0,
        attack_ms: 20,
        hold_ms: 10,
        release_ms: 20,
        ..Default::default()
    };
    let mut run = |l| mix.render(l, &[10000; 480], &[2000; 480], &[0; 480], &[4000; 480]);
    for _ in 0..3 {
        run(l);
    }
    let (v, m) = run(l);
    assert_eq!(v, [6000; 480]);
    assert_eq!([m.reduction_percent, m.system_reduction_percent], [100, 0]);
    l.ducking.target = DuckTarget::System;
    let (middle, m) = run(l);
    assert!(middle[0].abs_diff(6000) < 10);
    assert_eq!(middle[479], 9000);
    assert_eq!([m.reduction_percent, m.system_reduction_percent], [50, 50]);
    assert_eq!(run(l).0[479], 12000);
    l.ducking.target = DuckTarget::Both;
    l.ducking.floor_percent = 50;
    run(l);
    assert_eq!(run(l).0[479], 9000);
    l.duck_background = false;
    assert_eq!(run(l).0[479], 12500);
    assert_eq!(run(l).0[479], 16000);
    l.duck_background = true;
    for _ in 0..3 {
        run(l);
    }
    l.mute_all = true;
    assert_eq!(run(l).0, [0; 480]);
    l.mute_all = false;
    assert_eq!(run(l).0[0], 16000);
}

#[test]
fn routing_only_triggers_on_audible_selected_speech() {
    let mut router = Router::default();
    let mut l = on();
    l.ducking = Ducking {
        trigger: DuckTrigger::Microphone,
        target: DuckTarget::Both,
        floor_percent: 10,
        ..Default::default()
    };
    l.routes.stream.microphone = false;
    l.routes.recording.system = false;
    l.routes.monitor.presenter = false;
    let input = |v| InputBlock {
        pcm: [v; 480],
        ..Default::default()
    };
    let mut run = |l| {
        router.mix(
            l,
            &[[8000; 480]; 3],
            Some(&[4000; 480]),
            &input(3000),
            &input(5000),
        )
    };
    for _ in 0..6 {
        run(l);
    }
    let out = run(l);
    assert_eq!(out.stream.pcm, [17000; 480]);
    assert_eq!(out.recording.pcm, [7800; 480]);
    assert_eq!(out.monitor.pcm, [4300; 480]);
    assert_eq!(out.stream.meter.system_reduction_percent, 0);
    assert_eq!(out.recording.meter.system_reduction_percent, 0);
    assert_eq!(out.recording.meter.reduction_percent, 90);
    assert_eq!(out.monitor.meter.system_reduction_percent, 90);
    l.routes.monitor.presenter = true;
    l.routes.recording.microphone = false;
    let next = run(l);
    assert_eq!(next.recording.pcm, [12000; 480]);
    assert_eq!(next.monitor.pcm, [8300; 480]);
}

#[test]
fn trigger_reading_uses_the_loudest_complete_selected_window_per_output() {
    let mut router = Router::default();
    let mut l = on();
    l.microphone.percent = 50;
    l.routes.recording.microphone = false;
    l.routes.monitor.presenter = false;
    l.routes.monitor.microphone = false;
    let mut mic = InputBlock {
        pcm: [0; 960],
        ..Default::default()
    };
    mic.pcm[..480].fill(8000);
    let mut run = |l| {
        router.mix(
            l,
            &[[0; 960]; 3],
            Some(&[-3000; 960]),
            &mic,
            &InputBlock::default(),
        )
    };
    let first = run(l);
    assert_eq!(first.stream.meter.duck_rms, 4000);
    assert_eq!(first.recording.meter.duck_rms, 3000);
    assert_eq!(first.monitor.meter.duck_rms, 0);
    l.ducking.trigger = DuckTrigger::Presenter;
    assert_eq!(run(l).stream.meter.duck_rms, 3000);
    l.presenter.muted = true;
    assert_eq!(run(l).stream.meter.duck_rms, 0);
    l.presenter.muted = false;
    l.duck_background = false;
    assert_eq!(run(l).stream.meter.duck_rms, 0);
}

#[test]
fn slow_shallow_ramp_reaches_exact_floor_and_recovers() {
    let mut s = Ramp::default();
    let tuning = Ducking {
        floor_percent: 95,
        attack_ms: 500,
        release_ms: 3000,
        ..Default::default()
    };
    for _ in 0..24000 {
        s.advance(5 * PERCENT, tuning);
    }
    assert_eq!(s.value, 5 * PERCENT);
    for _ in 0..144000 {
        s.advance(0, tuning);
    }
    assert_eq!(s.value, 0);
}

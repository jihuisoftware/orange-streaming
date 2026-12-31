use super::*;
use crate::mix::{InputBlock, Levels, Router, SceneMix};

fn tune([low_db, mid_db, high_db]: [i8; 3]) -> SpeechEq {
    SpeechEq {
        low_db,
        mid_db,
        high_db,
    }
}

fn wave(i: usize, hz: u16, amplitude: f64) -> i16 {
    let phase = std::f64::consts::TAU * i as f64 * f64::from(hz) / f64::from(RATE);
    (amplitude * phase.sin()).round() as i16
}

#[test]
fn old_profiles_stay_byte_compatible_and_edits_are_complete_and_bounded() {
    let mut l = Levels::default();
    l.effects.mic_ms = 24;
    let old = serde_json::to_value(l).unwrap();
    for key in ["mic_eq", "presenter_eq"] {
        assert!(old["effects"].get(key).is_none());
        let mut wire = old.clone();
        wire["effects"][key] = serde_json::json!(tune([-9, 0, 9]));
        let loaded: Levels = serde_json::from_value(wire.clone()).unwrap();
        assert!(loaded.valid());
        assert_eq!(serde_json::to_value(loaded).unwrap(), wire);
        for band in ["low_db", "mid_db", "high_db"] {
            for invalid in [-10, 10] {
                let mut bad = wire.clone();
                bad["effects"][key][band] = invalid.into();
                assert!(!serde_json::from_value::<Levels>(bad).unwrap().valid());
            }
            let mut bad = wire.clone();
            bad["effects"][key].as_object_mut().unwrap().remove(band);
            assert!(serde_json::from_value::<Levels>(bad).is_err());
        }
        wire["effects"][key]["other"] = 1.into();
        assert!(serde_json::from_value::<Levels>(wire).is_err());
    }
}

#[test]
fn centre_gains_are_measured_independently_at_both_frame_rates() {
    for (index, hz) in SpeechEq::HZ.into_iter().enumerate() {
        for db in [-9, 0, 9] {
            let mut gains = [0; 3];
            gains[index] = db;
            let render = |block: usize| {
                let mut processor = Tone::default();
                (0..19200)
                    .map(|i| {
                        if i % block == 0 {
                            processor.configure(Some(tune(gains)));
                        }
                        processor.process(wave(i, hz, 5000.))
                    })
                    .collect::<Vec<_>>()
            };
            let pcm = render(1920);
            assert!(pcm == render(1600));
            let rms = (pcm[9600..].iter().map(|&x| (x * x) as f64).sum::<f64>() / 9600.).sqrt();
            let gain = 20. * (rms * std::f64::consts::SQRT_2 / 5000.).log10();
            assert!((gain - f64::from(db)).abs() < 0.01, "{hz} Hz {gain} dB");
        }
    }
}

#[test]
fn edits_blend_from_the_uninterrupted_old_signal_then_bypass_exactly() {
    let mut old = Tone::default();
    let mut next = Tone::default();
    for tone in [&mut old, &mut next] {
        tone.configure(Some(tune([9, 0, 0])));
    }
    for i in 0..1920 {
        let v = wave(i, 160, 5000.);
        assert_eq!(old.process(v), next.process(v));
    }
    next.configure(None);
    for i in 0..480 {
        let v = wave(i + 1920, 160, 5000.);
        let fraction = (i as f64 / f64::from(FADE)).min(1.);
        let expected =
            (old.process(v) as f64 * (1. - fraction) + f64::from(v) * fraction).round() as i64;
        assert!(next.process(v).abs_diff(expected) <= 1);
    }
    assert!(!next.active());
    for v in [i16::MIN, -1, 0, 1, i16::MAX] {
        assert_eq!(next.process(v), i64::from(v));
    }
}

#[test]
fn sends_resets_and_interrupts_never_release_another_voices_filter_tail() {
    const N: usize = 1920;
    let mut router = Router::default();
    let mut l = Levels::default();
    l.effects.mic_eq = Some(tune([6, 0, 0]));
    l.effects.presenter_eq = Some(tune([-6, 0, 0]));
    l.routes.stream.presenter = false;
    l.routes.recording.microphone = false;
    l.routes.monitor.microphone = false;
    l.routes.monitor.presenter = false;
    let media = [[101; N]; 3];
    let role = std::array::from_fn(|i| wave(i, 160, 5000.));
    let mut mic = InputBlock {
        reset: false,
        pcm: role,
        consumed: N,
        ..Default::default()
    };
    let system = InputBlock {
        pcm: [199; N],
        ..Default::default()
    };
    let out = router.mix(l, &media, Some(&role), &mic, &system);
    assert!((9900..=10000).contains(&(out.stream.pcm[1575] - 300)));
    assert!((2450..=2550).contains(&(out.recording.pcm[1575] - 300)));
    assert_eq!(out.monitor.pcm, [300; N]);
    mic.reset = true;
    mic.pcm = [0; N];
    let out = router.mix(l, &media, Some(&[0; N]), &mic, &system);
    assert_eq!(out.stream.pcm, [300; N]);
    assert_eq!(out.recording.pcm, [300; N]);
    mic.reset = false;
    mic.pcm = role;
    router.mix(l, &media, Some(&role), &mic, &system);
    l.routes.stream.microphone = false;
    l.mute_all = true;
    let muted = router.mix(l, &media, Some(&role), &mic, &system);
    assert_eq!(muted.stream.pcm, [0; N]);
    l.mute_all = false;
    l.routes.stream.microphone = true;
    mic.pcm = [0; N];
    let restored = router.mix(l, &media, None, &mic, &system);
    assert_eq!(restored.stream.pcm, [300; N]);
    assert_eq!(restored.recording.pcm, [300; N]);
}

#[test]
fn boosts_use_wide_headroom_before_faders_limiter_and_duck_meter() {
    let mut mixer = SceneMix::default();
    let mut l = Levels::default();
    l.effects.presenter_eq = Some(tune([0, 9, 0]));
    l.presenter.percent = 30;
    let role: [i16; 1920] = std::array::from_fn(|i| wave(i, 1600, 30000.));
    let (pcm, m) = mixer.render(l, &[0; 1920], &role, &[0; 1920], &[0; 1920]);
    assert!(!m.clipped);
    assert!((25000..=25400).contains(&pcm[1507]));
    l.presenter.percent = 150;
    l.duck_background = true;
    l.effects.ceiling_db = Some(-6);
    let (pcm, m) = mixer.render(l, &[0; 1920], &role, &[0; 1920], &[0; 1920]);
    assert_eq!(m.duck_rms, u16::MAX);
    assert!(m.limit_reduction_percent > 0);
    assert!(pcm.iter().all(|s| s.unsigned_abs() <= 16423));
}

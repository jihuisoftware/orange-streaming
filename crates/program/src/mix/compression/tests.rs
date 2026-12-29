use super::*;
use crate::mix::{InputBlock, Levels, Router, SceneMix};
use serde_json::json;

#[test]
fn settings_are_optional_and_invalid_controls_fail_closed() {
    let mut levels = Levels::default();
    let legacy = serde_json::to_value(levels).unwrap();
    assert!(legacy.get("effects").is_none());
    levels.effects.noise_floor_db = Some(-48);
    let mut wire = serde_json::to_value(levels).unwrap();
    assert!(wire["effects"].get("presenter_compressor").is_none());
    assert!(wire["effects"].get("mic_compressor").is_none());
    assert_eq!(
        serde_json::from_value::<Levels>(wire.clone()).unwrap(),
        levels
    );
    for path in ["presenter_compressor", "mic_compressor"] {
        let tune = Compressor::default();
        wire["effects"][path] = json!(tune);
        assert!(
            serde_json::from_value::<Levels>(wire.clone())
                .unwrap()
                .valid()
        );
        for (field, n) in [
            ("ratio", 1),
            ("ratio", 11),
            ("threshold_db", -41),
            ("threshold_db", -2),
            ("attack_ms", 0),
            ("attack_ms", 101),
            ("release_ms", 39),
            ("release_ms", 1201),
        ] {
            let mut bad = wire.clone();
            bad["effects"][path][field] = n.into();
            assert!(!serde_json::from_value::<Levels>(bad).unwrap().valid());
        }
        let mut bad = wire.clone();
        bad["effects"][path]["extra"] = true.into();
        assert!(serde_json::from_value::<Levels>(bad).is_err());
    }
    let mut bad = [i16::MIN, -3, 0, 241, i16::MAX];
    let input = bad;
    assert_eq!(
        Envelope::default().apply(
            Some(Compressor {
                ratio: 0,
                ..Default::default()
            }),
            &mut bad
        ),
        0
    );
    assert_eq!(bad, input);
}

#[test]
fn peak_curve_attack_and_release_match_the_sample_clock() {
    let settings = Compressor {
        threshold_db: -24,
        ratio: 4,
        attack_ms: 10,
        release_ms: 100,
    };
    let mut state = Envelope::default();
    let mut quiet = [123; 480];
    assert_eq!(state.apply(Some(settings), &mut quiet), 0);
    assert_eq!(quiet, [123; 480]);
    let mut loud = [i16::MIN; 527];
    let reduction = state.apply(Some(settings), &mut loud);
    // Full-scale peak is 24 dB above threshold, so the target reduction
    // is 18 dB. The first detector interval closes on sample 48.
    let goal = 10_f64.powf(-18. / 20.);
    let at_attack = goal + (1. - goal) * (-1.0_f64).exp();
    assert_eq!(loud[0], i16::MIN);
    assert_eq!(loud[526], (-32768. * at_attack).round() as i16);
    assert_eq!(reduction, (-200. * at_attack.log10()).round() as u16);
    let mut more = [i16::MAX; 48000];
    assert_eq!(state.apply(Some(settings), &mut more), 180);
    assert_eq!(more[47999], (32767. * goal).round() as i16);
    let mut silence = [0; 4800];
    state.apply(Some(settings), &mut silence);
    assert_eq!(silence, [0; 4800]);
    assert!(state.gain > 0.62 && state.gain < 0.67);
    let mut dry = [i16::MIN; 120];
    assert_eq!(state.apply(None, &mut dry), 0);
    assert_eq!(dry, [i16::MIN; 120]);
    state.apply(Some(settings), &mut dry);
    assert_eq!(dry[0], i16::MIN);
}

#[test]
fn envelope_and_knee_are_continuous_across_video_rates() {
    let tune = Compressor::default();
    let mut last = 1.;
    for peak in 0..=32768 {
        let g = tune.target(peak);
        assert!(g <= last && g > 0. && last - g < 0.001);
        last = g;
    }
    let pcm: Vec<_> = (0..48000)
        .map(|i| {
            if i % 8230 < 3620 {
                ((i * 53) % 60000 - 30000) as i16
            } else {
                123
            }
        })
        .collect();
    let process = |size| {
        let mut out = pcm.clone();
        let mut state = Envelope::default();
        for block in out.chunks_mut(size) {
            state.apply(Some(tune), block);
        }
        out
    };
    let expected = process(48000);
    for size in [1, 47, 48, 101, 1600, 1920] {
        assert!(process(size) == expected);
    }
}

#[test]
fn gates_and_device_reset_isolate_mic_and_presenter_envelopes() {
    const N: usize = 1600;
    let mut router = Router::default();
    let mut l = Levels::default();
    l.effects.mic_compressor = Some(Compressor::default());
    l.effects.presenter_compressor = Some(Compressor::default());
    l.routes.recording.microphone = false;
    l.routes.stream.presenter = false;
    l.routes.monitor.microphone = false;
    l.routes.monitor.presenter = false;
    let mut mic = InputBlock {
        reset: false,
        pcm: [16000; N],
        consumed: N,
        ..Default::default()
    };
    let system = InputBlock {
        reset: false,
        pcm: [100; N],
        ..Default::default()
    };
    let media = [[200; N]; 3];
    let role = [8000; N];
    let out = router.mix(l, &media, Some(&role), &mic, &system);
    assert!(out.stream.meter.mic_compression_db10 > 65);
    assert_eq!(out.stream.meter.presenter_compression_db10, 0);
    assert_eq!(out.recording.meter.mic_compression_db10, 0);
    assert!(out.recording.meter.presenter_compression_db10 > 25);
    assert_eq!(out.monitor.pcm, [300; N]);
    mic.reset = true;
    let out = router.mix(l, &media, Some(&role), &mic, &system);
    assert_eq!(out.stream.pcm[0], 16300);
    assert!(out.recording.pcm[0] < 7000);
    l.mute_all = true;
    let out = router.mix(l, &media, Some(&role), &mic, &system);
    assert_eq!(out.recording.pcm, [0; N]);
    assert_eq!(out.recording.meter.presenter_compression_db10, 0);
    l.mute_all = false;
    mic.reset = false;
    let out = router.mix(l, &media, Some(&role), &mic, &system);
    assert_eq!(out.recording.pcm[0], 8300);
    assert_eq!(out.stream.pcm[0], 16300);
}

#[test]
fn raw_meters_are_preserved_and_limiter_still_bounds_the_transient() {
    let mut l = Levels::default();
    l.effects.mic_compressor = Some(Compressor::default());
    l.effects.presenter_compressor = Some(Compressor::default());
    l.effects.ceiling_db = Some(-6);
    let mut bus = SceneMix::default();
    let (out, m) = bus.render(l, &[0; 1920], &[24000; 1920], &[25000; 1920], &[0; 1920]);
    assert_eq!((m.presenter, m.microphone), (24000, 25000));
    assert!(m.mic_compression_db10 > 80 && m.presenter_compression_db10 > 80);
    assert!(m.limit_reduction_percent > 0);
    assert!(out.iter().all(|n| n.unsigned_abs() <= 16423));
}

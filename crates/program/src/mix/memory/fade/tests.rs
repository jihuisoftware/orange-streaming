use super::*;
use crate::mix::{InputBlock, Router};

fn test_input<const N: usize>() -> InputBlock<N> {
    InputBlock {
        pcm: [1000; N],
        reset: false,
        consumed: N,
        ..Default::default()
    }
}

fn exercise<const N: usize>() {
    let mut router = Router::default();
    let mut from = Levels::default();
    from.programme.percent = 50;
    from.routes.stream.programme = false;
    from.routes.monitor.system = false;
    let mut target = Levels::default();
    target.microphone.percent = 120;
    target.presenter.percent = 80;
    target.system.percent = 50;
    target.routes.stream.system = false;
    target.routes.monitor.microphone = false;
    target.routes.monitor.presenter = false;
    let media = [[1000; N]; 3];
    let voice = [1000; N];
    let input = test_input();
    router.mix(from, &media, Some(&voice), &input, &input);
    // A 125 ms ramp ends in the middle of a block at both rates.
    for block in 0..5 {
        let elapsed = block * N;
        let result = router.mix_fading(
            target,
            &media,
            Some(&voice),
            &input,
            &input,
            Some(Fade {
                from,
                duration_ms: 125,
                elapsed_48k: elapsed as u64,
            }),
        );
        for i in 0..N {
            let t = (elapsed + i).min(6000) as f64 / 6000.;
            for (value, expected) in [
                (result.stream.pcm[i], 2000. + 1000. * t),
                (result.recording.pcm[i], 3500.),
                (result.monitor.pcm[i], 500. + 1000. * t),
            ] {
                assert!(
                    (f64::from(value) - expected).abs() <= 1.,
                    "{i} expected {expected} actual {value}"
                );
            }
        }
    }
}
#[test]
fn recall_fade_uses_each_prior_send_and_all_four_faders() {
    exercise::<1920>();
    exercise::<1600>();
}

#[test]
fn recall_fade_never_reopens_a_muted_channel_or_overflows_a_wide_sum() {
    let mut from = Levels::default();
    from.programme.percent = 150;
    let input = test_input::<1920>();
    let mut target = Levels::default();
    target.programme.percent = 0;
    target.presenter.muted = true;
    target.routes.stream.microphone = false;
    target.routes.stream.system = false;
    target.routes.recording = target.routes.stream;
    target.routes.monitor = target.routes.stream;
    let signal = [[i32::MIN; 1920]; 3];
    let ramp = Some(Fade {
        from,
        duration_ms: u16::MAX,
        elapsed_48k: 123456,
    });
    let mut router = Router::default();
    let muted = router.mix_fading(target, &signal, Some(&input.pcm), &input, &input, ramp);
    assert_eq!(muted.stream.pcm, [0; 1920]);
    target.programme.percent = 25;
    let loud = router.mix_fading(target, &signal, None, &input, &input, ramp);
    assert_eq!(loud.recording.pcm, [i16::MIN; 1920]);
    target.mute_all = true;
    assert_eq!(
        router
            .mix_fading(target, &signal, None, &input, &input, ramp)
            .monitor
            .pcm,
        [0; 1920]
    );
}

#[test]
fn recall_fade_is_opt_in_and_only_valid_for_recalls() {
    use crate::mix::memory::Edit;
    let old =
        serde_json::json!({"action":"recall","slot":"A","revision":2,"mix":1,"gate":0,"locks":0});
    let mut edit: Edit = serde_json::from_value(old.clone()).unwrap();
    assert!(edit.valid());
    assert_eq!(serde_json::to_value(edit).unwrap(), old);
    for (ms, ok) in [
        (1, false),
        (99, false),
        (100, true),
        (10_000, true),
        (10_001, false),
    ] {
        edit.fade_ms = ms;
        assert_eq!(edit.valid(), ok);
    }
    for action in [super::super::Action::Store, super::super::Action::Clear] {
        edit.action = action;
        edit.fade_ms = 500;
        assert!(!edit.valid());
    }
}

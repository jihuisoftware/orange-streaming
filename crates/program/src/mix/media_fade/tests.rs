use super::*;
fn edit(revision: u64, ms: u16, to: [Option<u8>; 3]) -> Edit {
    Edit {
        revision,
        gate: 3,
        fade_ms: ms,
        targets: Targets {
            stream: to[0],
            recording: to[1],
            monitor: to[2],
        },
    }
}

#[test]
fn media_fade_is_sample_accurate_and_independent_of_frame_rate() {
    fn trial<const N: usize>() {
        let mut c = Controller::default();
        let first = edit(0, 571, [Some(0), None, Some(75)]);
        let mut signal = [[220_000; N], [i32::MIN; N], [-120_000; N]];
        let input = signal;
        c.advance::<N>(0, Some(3)).0.apply(&mut signal);
        assert_eq!(signal, input);
        assert_eq!(c.request(first, 3), Ok(1));
        let start = N as u64;
        let mut receipts = 0;
        for i in 0..25 {
            let (block, event) = c.advance::<N>(start + (i * N) as u64, Some(3));
            if let Some(e) = event {
                assert!(e.valid() && e.sample_48k == start && e.from == [FULL; 3]);
                receipts += 1;
            }
            let mut data = input;
            block.apply(&mut data);
            for n in 0..N {
                let progress = ((i * N + n) as f64 / (571. * 48.)).min(1.);
                assert!((data[0][n] as f64 - 220000. * (1. - progress)).abs() < 1.2);
                assert_eq!(data[1][n], i32::MIN);
                assert!((data[2][n] as f64 + 120000. * (1. - 0.25 * progress)).abs() < 1.2);
            }
            assert!(c.snapshot().valid());
        }
        assert_eq!(receipts, 1);
        assert_eq!(c.snapshot().lanes[0].current, 0);
        assert_eq!(c.snapshot().lanes[2].current, 750000);
    }
    trial::<1600>();
    trial::<1920>();
}

#[test]
fn media_fade_retargets_from_instantaneous_gain_and_keeps_untouched_lanes() {
    let mut c = Controller::default();
    let first = edit(0, 1000, [Some(0), Some(20), None]);
    c.request(first, 3).unwrap();
    c.advance::<1920>(0, Some(3));
    let second = edit(1, 500, [Some(100), None, None]);
    c.request(second, 3).unwrap();
    let (block, event) = c.advance::<1920>(12000, Some(3));
    assert_eq!(event.unwrap().from, [750000, 800000, FULL]);
    let mut pcm = [[10000; 1920]; 3];
    block.apply(&mut pcm);
    assert_eq!(pcm[0][0], 7500);
    assert_eq!(pcm[1][0], 8000);
    assert!(pcm[1][1919] < 8000 && pcm[0][1919] > 7500);
    let (block, _) = c.advance::<1920>(48000, Some(3));
    let mut pcm = [[10000; 1920]; 3];
    block.apply(&mut pcm);
    assert_eq!(pcm, [[10000; 1920], [2000; 1920], [10000; 1920]]);
}

#[test]
fn media_fade_retries_are_idempotent_and_cover_prevents_replay() {
    let mut c = Controller::default();
    let first = edit(0, 1000, [Some(0), None, None]);
    assert_eq!(c.request(first, 3), Ok(1));
    assert_eq!(c.request(first, 3), Ok(1));
    assert!(c.request(edit(1, 10, [None, Some(40), None]), 3).is_err());
    c.advance::<1600>(0, Some(3));
    assert_eq!(c.request(first, 3), Ok(1));
    assert!(c.request(edit(0, 120, [Some(70), None, None]), 3).is_err());
    let held = c.advance::<1600>(24000, None).1.unwrap();
    assert!(held.valid() && held.outcome == Outcome::Held);
    assert_eq!(held.from[0], FULL / 2);
    assert!(c.advance::<1600>(25600, None).1.is_none());
    assert!(c.request(first, 5).is_err());
    c.advance::<1600>(96000, Some(5));
    assert_eq!(c.snapshot().lanes[0].current, FULL / 2);
    let next = Edit {
        revision: 2,
        gate: 5,
        ..first
    };
    assert_eq!(c.request(next, 5), Ok(3));
    let cancel = c.advance::<1600>(97600, None).1.unwrap();
    assert!(cancel.valid() && cancel.outcome == Outcome::Cancelled && cancel.revision == 3);
    assert_eq!(c.snapshot().lanes[0].target, FULL / 2);
    assert!(c.request(next, 5).is_err());
}

#[test]
fn media_fade_refuses_unknown_buses_overgain_and_out_of_range_durations() {
    let mut c = Controller::default();
    for e in [
        edit(0, 1, [None; 3]),
        edit(0, 10001, [Some(0); 3]),
        edit(0, 0, [Some(101); 3]),
    ] {
        assert!(c.request(e, 3).is_err());
    }
    let mut wire = serde_json::to_value(edit(0, 0, [Some(100); 3])).unwrap();
    wire["targets"]["microphone"] = 0.into();
    assert!(serde_json::from_value::<Edit>(wire).is_err());
    assert_eq!(c.snapshot().revision, 0);
}

#[test]
fn media_fade_never_grants_a_route_or_changes_voice_mic_and_system_audio() {
    use crate::mix::{InputBlock, Levels, Router};
    let mut c = Controller::default();
    let mut router = Router::default();
    let mut levels = Levels::default();
    levels.routes.recording.microphone = false;
    levels.routes.stream.system = false;
    levels.routes.monitor.programme = false;
    let mic = InputBlock {
        pcm: [500; 1600],
        ..Default::default()
    };
    let system = InputBlock {
        pcm: [1000; 1600],
        ..Default::default()
    };
    let voice = [3000; 1600];
    c.request(edit(0, 150, [Some(0); 3]), 3).unwrap();
    for tick in 0..12 {
        let mut media = [[10000; 1600]; 3];
        let (b, _) = c.advance::<1600>(tick * 1600, Some(3));
        b.apply(&mut media);
        let outputs = router.mix(levels, &media, Some(&voice), &mic, &system);
        for i in 0..1600 {
            let sample = (tick * 1600 + i as u64).min(7200);
            let level = ((7200 - sample) * 10000 / 7200) as i16;
            assert!(outputs.stream.pcm[i].abs_diff(3500 + level) <= 1);
            assert!(outputs.recording.pcm[i].abs_diff(4000 + level) <= 1);
            assert_eq!(outputs.monitor.pcm[i], 4500);
        }
    }
}

#[test]
fn media_fade_validates_receipts_and_uses_full_precision_for_wide_sums() {
    let mut c = Controller::default();
    c.request(edit(0, 0, [Some(50), Some(0), None]), 3).unwrap();
    let (b, event) = c.advance::<2>(6400, Some(3));
    let mut pcm = [[i32::MIN, i32::MAX]; 3];
    b.apply(&mut pcm);
    assert_eq!(
        pcm,
        [[i32::MIN / 2, i32::MAX / 2], [0, 0], [i32::MIN, i32::MAX]]
    );
    let e = event.unwrap();
    assert!(e.valid());
    assert!(!Event { revision: 0, ..e }.valid());
    assert!(
        !Event {
            outcome: Outcome::Held,
            ..e
        }
        .valid()
    );
    assert!(
        !Event {
            to: [Some(FULL + 1); 3],
            ..e
        }
        .valid()
    );
    let mut state = c.snapshot();
    state.lanes[0].target = FULL;
    assert!(!state.valid());
}

fn planned(prior: u64, round: u64, targets: [Option<u8>; 3]) -> Scheduled {
    let [stream, recording, monitor] = targets;
    Scheduled {
        prior,
        gate: 3,
        origin: Origin {
            run: 10,
            round,
            index: 2,
            scene: 99,
            requested: Spec {
                fade_ms: 500,
                targets: Targets {
                    stream,
                    recording,
                    monitor,
                },
            },
        },
    }
}

#[test]
fn playlist_fade_respects_manual_ownership_even_on_the_same_sample() {
    let mut c = Controller::default();
    let request = edit(0, 0, [Some(17), None, None]);
    c.request(request, 3).unwrap();
    let plan = planned(0, 1, [Some(0), Some(50), Some(25)]);
    let (block, [manual, automatic]) = c.advance_with::<1920>(1920, Some(3), Some(plan));
    assert_eq!(manual.unwrap().revision, 1);
    let automatic = automatic.unwrap();
    assert_eq!(automatic.revision, 2);
    assert_eq!(automatic.to, [None, Some(500000), Some(250000)]);
    assert!(automatic.valid() && automatic.description().contains("推流现场优先"));
    let mut pcm = [[10000; 1920]; 3];
    block.apply(&mut pcm);
    assert_eq!(pcm[0], [1700; 1920]);
    assert!(pcm[1][1919] < 10000 && pcm[2][1919] < pcm[1][1919]);
    assert_eq!(c.request(request, 3), Ok(1));
    assert_eq!(c.snapshot().manual, [1, 0, 0]);
    let (_, events) =
        c.advance_with::<1920>(48000, Some(3), Some(planned(0, 2, [Some(100), None, None])));
    let skipped = events[1].unwrap();
    assert_eq!(skipped.revision, 2);
    assert_eq!(skipped.outcome, Outcome::Overridden);
    assert!(skipped.valid() && skipped.to == [None; 3]);
    assert_eq!(c.snapshot().lanes[0].current, 170000);
    let (_, events) =
        c.advance_with::<1920>(96000, Some(3), Some(planned(2, 1, [Some(100), None, None])));
    assert_eq!(events[1].unwrap().to, [Some(FULL), None, None]);
    assert_eq!(c.snapshot().revision, 3);
}

#[test]
fn playlist_fade_retargets_long_curves_and_cannot_cross_standby() {
    let mut c = Controller::default();
    let a = planned(0, 1, [Some(0), Some(50), None]);
    c.advance_with::<1600>(0, Some(3), Some(a));
    let (_, events) =
        c.advance_with::<1600>(9600, Some(3), Some(planned(0, 1, [Some(25), None, None])));
    assert_eq!(events[1].unwrap().from, [600000, 800000, FULL]);
    let (_, events) = c.advance_with::<1600>(14400, None, Some(a));
    assert_eq!(events[0].unwrap().outcome, Outcome::Held);
    assert!(events[1].is_none());
    let before = c.snapshot();
    let (_, events) = c.advance_with::<1600>(16000, Some(5), Some(a));
    assert_eq!(events, [None, None]);
    assert_eq!(before.revision, c.snapshot().revision);
    let mut bad = before.last.unwrap();
    bad.playlist = Some(a.origin);
    assert!(!bad.valid());
}

#[test]
fn playlist_fade_rejects_mismatched_receipts_and_preserves_older_manual_logs() {
    let mut c = Controller::default();
    c.request(edit(0, 0, [None, None, Some(0)]), 3).unwrap();
    let manual = c.advance::<1600>(1600, Some(3)).1.unwrap();
    let old = serde_json::to_value(manual).unwrap();
    assert!(old.get("playlist").is_none());
    assert_eq!(serde_json::from_value::<Event>(old).unwrap(), manual);
    let (_, events) = c.advance_with::<1600>(
        3200,
        Some(3),
        Some(planned(1, 4, [Some(50), None, Some(100)])),
    );
    let event = events[1].unwrap();
    assert!(event.valid());
    assert!(
        !Event {
            to: [Some(0), None, None],
            ..event
        }
        .valid()
    );
    assert!(
        !Event {
            outcome: Outcome::Overridden,
            ..event
        }
        .valid()
    );
    assert!(
        !Event {
            fade_ms: 701,
            ..event
        }
        .valid()
    );
    let mut invalid = event;
    invalid.playlist.as_mut().unwrap().index = 0;
    assert!(!invalid.valid());
}

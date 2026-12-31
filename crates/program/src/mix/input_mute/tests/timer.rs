use super::*;
use std::time::{Duration, Instant};

const DEVICE: Capture = Capture {
    instance: 72,
    reconnects: 1,
    signal_breaks: 0,
};

fn command(seconds: u8) -> Edit {
    Edit::TimedMicrophone(TimedMicrophone {
        revision: 1,
        mix: 7,
        gate: 2,
        through_48k: 1920,
        seconds,
        capture: DEVICE,
    })
}

fn running(now: Instant) -> Controller {
    let mut c = locked();
    c.request(command(5), LIVE).unwrap();
    let locks = c.begin_block(1920..3840, LIVE, true, Some(DEVICE), now);
    assert!(!locks.microphone && locks.system);
    assert_eq!(
        c.finish(3840).unwrap().outcome,
        Outcome::Timed { seconds: 5 }
    );
    assert_eq!(c.remaining_ms(now), Some(4960));
    assert!(c.request(command(5), LIVE).is_err());
    c
}

#[test]
fn same_device_signal_break_invalidates_the_review_and_the_mixed_block() {
    let legacy = serde_json::json!({"active":true,"instance":72,"reconnects":1});
    assert_eq!(Capture::current(&legacy), Some(DEVICE));
    assert_eq!(
        serde_json::from_value::<Capture>(serde_json::to_value(DEVICE).unwrap()).unwrap(),
        DEVICE
    );
    let mut current = legacy;
    current["signal_breaks"] = serde_json::json!("0");
    assert_eq!(Capture::current(&current), None);
    current["signal_breaks"] = 1.into();
    let resumed = Capture::current(&current).unwrap();
    assert_ne!(resumed, DEVICE);
    let now = Instant::now();
    let mut pending = locked();
    pending.request(command(5), LIVE).unwrap();
    assert!(
        pending
            .begin_block(1920..3840, LIVE, true, Some(resumed), now)
            .microphone
    );
    assert_eq!(pending.finish(3840).unwrap().outcome, Outcome::Cancelled);
    let mut live = running(now);
    assert!(
        !live
            .begin_block(3840..5760, LIVE, false, Some(DEVICE), now)
            .microphone
    );
    assert!(live.check_capture(3840, Some(resumed)).unwrap().microphone);
    assert_eq!(live.finish(5760).unwrap().outcome, Outcome::Relocked);
    assert!(live.remaining_ms(now).is_none());
}

#[test]
fn only_known_durations_and_current_routes_are_accepted() {
    let now = Instant::now();
    let mut c = locked();
    for seconds in [0, 1, 4, 6, 61, 255] {
        assert!(c.request(command(seconds), LIVE).is_err());
    }
    let mut v = serde_json::to_value(command(15)).unwrap();
    assert_eq!(v["action"], "timed_microphone");
    v["input"] = "system".into();
    assert!(serde_json::from_value::<Edit>(v).is_err());
    for (fresh, permit, capture) in [
        (false, LIVE, Some(DEVICE)),
        (true, None, Some(DEVICE)),
        (true, LIVE, None),
        (
            true,
            LIVE,
            Some(Capture {
                instance: 73,
                ..DEVICE
            }),
        ),
    ] {
        let mut c = locked();
        let cmd = command(15);
        c.request(cmd, LIVE).unwrap();
        c.request(cmd, LIVE).unwrap();
        assert!(c.request(command(30), LIVE).is_err());
        let locks = c.begin_block(1920..3840, permit, fresh, capture, now);
        assert!(locks.holds(Input::Both));
        assert_eq!(c.finish(3840).unwrap().outcome, Outcome::Cancelled);
        assert!(c.remaining_ms(now).is_none());
    }
}

#[test]
fn each_rate_stops_on_the_last_whole_block_without_a_desktop() {
    let now = Instant::now();
    for size in [1600u64, 1920, 1024] {
        for seconds in DURATIONS {
            let mut c = locked();
            c.request(command(seconds), LIVE).unwrap();
            let end = 1920 + 48000 * u64::from(seconds);
            let mut sample = 1920;
            while sample + size <= end {
                let pair = c.begin_block(
                    sample..sample + size,
                    LIVE,
                    sample == 1920,
                    Some(DEVICE),
                    now,
                );
                assert!(!pair.microphone && pair.system);
                sample += size;
                c.finish(sample);
            }
            let locks = c.begin_block(sample..sample + size, LIVE, false, Some(DEVICE), now);
            assert!(locks.holds(Input::Both));
            let e = c.finish(sample + size).unwrap();
            assert!(e.valid() && e.outcome == Outcome::Relocked && e.revision == 3);
            assert!(e.sample_48k <= end && e.sample_48k + size > end);
            assert!(c.remaining_ms(now).is_none());
            assert!(c.request(command(seconds), LIVE).is_err());
        }
    }
}

#[test]
fn stale_clock_cover_mix_and_device_changes_relock_before_routing() {
    let now = Instant::now();
    for (at, permit, device, first) in [
        (now + Duration::from_secs(5), LIVE, Some(DEVICE), 3840),
        (now, None, Some(DEVICE), 3840),
        (now, Some(Permit { mix: 7, gate: 3 }), Some(DEVICE), 3840),
        (now, Some(Permit { mix: 8, gate: 2 }), Some(DEVICE), 3840),
        (now, LIVE, None, 3840),
        (
            now,
            LIVE,
            Some(Capture {
                reconnects: 2,
                ..DEVICE
            }),
            3840,
        ),
        (now, LIVE, Some(DEVICE), 5760),
    ] {
        let mut c = running(now);
        assert!(
            c.begin_block(first..first + 1920, permit, false, device, at)
                .microphone
        );
        assert_eq!(c.finish(first + 1920).unwrap().outcome, Outcome::Relocked);
        assert!(
            c.begin_block(first + 1920..first + 3840, LIVE, true, Some(DEVICE), at)
                .microphone
        );
        assert!(c.finish(first + 3840).is_none());
    }
}

#[test]
fn simultaneous_edits_and_mid_read_reconnect_cannot_preserve_a_timed_release() {
    let now = Instant::now();
    let mut c = running(now);
    c.request(
        Edit::Release {
            input: Input::System,
            revision: 2,
            mix: 7,
            gate: 2,
            through_48k: 3840,
        },
        LIVE,
    )
    .unwrap();
    assert_eq!(
        c.begin_block(3840..5760, LIVE, true, Some(DEVICE), now),
        Locks::default()
    );
    c.finish(5760);
    assert_eq!(c.remaining_ms(now), Some(4920));
    c.request(
        Edit::Mute {
            input: Input::System,
        },
        None,
    )
    .unwrap();
    c.begin_block(5760..7680, LIVE, false, Some(DEVICE), now);
    assert!(c.check_capture(5760, Some(DEVICE)).is_none());
    assert!(c.check_capture(5760, None).unwrap().holds(Input::Both));
    let event = c.finish(7680).unwrap();
    assert_eq!(event.input, Input::Both);
    assert_eq!(event.outcome, Outcome::Relocked);
    let mut c = running(now);
    c.request(Edit::Mute { input: Input::Both }, None).unwrap();
    assert!(
        c.begin_block(3840..5760, LIVE, false, Some(DEVICE), now)
            .holds(Input::Both)
    );
    assert_eq!(c.finish(5760).unwrap().outcome, Outcome::Muted);
    assert!(c.remaining_ms(now).is_none());
}

#[test]
fn expiration_discards_delayed_microphone_samples_on_all_three_buses() {
    use crate::mix::{InputBlock, Router};
    let now = Instant::now();
    let mut c = running(now);
    let mut raw = Levels::default();
    raw.effects.mic_ms = 40;
    raw.routes.monitor.microphone = true;
    let mut router = Router::default();
    const N: usize = 1920;
    let block = InputBlock {
        pcm: [600; N],
        reset: false,
        queued: 0,
        consumed: N,
        ..Default::default()
    };
    for (index, expected) in [0, 600, 0, 0].into_iter().enumerate() {
        let at = if index < 2 {
            now
        } else {
            now + Duration::from_secs(6)
        };
        let sample = 3840 + index as u64 * N as u64;
        let locks = c.begin_block(sample..sample + N as u64, LIVE, false, Some(DEVICE), at);
        let output = router.mix(
            locks.apply(raw),
            &[[0; N]; 3],
            None,
            &block,
            &InputBlock::default(),
        );
        for bus in [output.stream, output.recording, output.monitor] {
            assert_eq!(bus.pcm.iter().copied().max(), Some(expected));
        }
        c.finish(sample + N as u64);
    }
}

//! Check both deadline expiry and early relocking with generated PCM.
//! The two receivers and the private recording carry different buses.
use super::*;
use orange_program::mix::{
    Levels,
    input_mute::{Capture, Outcome, TimedMicrophone},
};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "synthetic shared capture, two independent FFmpeg receivers and MP4"]
async fn timed_microphone_cuts_both_streams_then_only_the_recording() {
    exercise(Trial::Timer).await;
}

async fn microphone(mixer: &Mixer, seconds: u8) -> MuteEdit {
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        let mix = mixer.snapshot();
        if let Some(capture) = Capture::current(&mix["microphone"]) {
            let status = reading(mixer);
            assert!(status.locks().microphone && !status.locks().system);
            return MuteEdit::TimedMicrophone(TimedMicrophone {
                capture,
                seconds,
                revision: status.revision(),
                gate: 0,
                mix: mix["version"].as_u64().unwrap(),
                through_48k: status.through_48k,
            });
        }
        assert!(Instant::now() < until);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn restored(mixer: &Mixer, open: MuteEvent) -> MuteEvent {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let status = reading(mixer);
        if status.revision() > open.revision {
            let e = status.last.unwrap();
            assert_eq!(e.outcome, Outcome::Relocked);
            assert_eq!(e.revision, open.revision + 1);
            assert!(e.locks.microphone && !e.locks.system);
            assert!(mixer.snapshot()["microphone_timer"]["remaining_ms"].is_null());
            hold_window(mixer, e.sample_48k).await;
            return e;
        }
        assert!(Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

pub(super) async fn contributions(
    room: &Room,
    stop: &watch::Sender<bool>,
    mut levels: Levels,
) -> (Vec<MuteEvent>, u64) {
    let mixer = &room.mixer;
    let lock = change_mute(
        room,
        stop,
        MuteEdit::Mute {
            input: Input::Microphone,
        },
    )
    .await;
    let first = microphone(mixer, 5).await;
    let on = change_mute(room, stop, first).await;
    assert_eq!(on.outcome, Outcome::Timed { seconds: 5 });
    assert!(
        mixer.snapshot()["microphone_timer"]["remaining_ms"]
            .as_u64()
            .is_some_and(|ms| (1..=4000).contains(&ms))
    );
    assert_eq!(send_mute(room, stop, first)["error"], "input mute changed");
    let expired = restored(mixer, on).await;
    assert!((4 * 48000..=5 * 48000).contains(&(expired.sample_48k - on.sample_48k)));
    std::mem::swap(&mut levels.routes.stream, &mut levels.routes.recording);
    let version = mixer.set(11, levels).unwrap();
    let changed = applied(mixer, version).await;
    // Check the quiet recording and the unchanged system bus at the route boundary.
    let second = microphone(mixer, 15).await;
    let local = change_mute(room, stop, second).await;
    assert_eq!(local.outcome, Outcome::Timed { seconds: 15 });
    levels.system.percent = 38;
    let next = mixer.set(version, levels).unwrap();
    let closed = restored(mixer, local).await;
    assert!(closed.sample_48k - local.sample_48k < 3 * 48000);
    let snapshot = mixer.snapshot();
    assert_eq!(snapshot["applied_version"], next);
    assert!(snapshot["applied_sample"].as_u64().unwrap() >= closed.sample_48k);
    assert_eq!(send_mute(room, stop, second)["error"], "input mute changed");
    (vec![lock, on, expired, local, closed], changed)
}

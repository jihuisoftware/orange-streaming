use super::super::{
    Operation, Recorder, Request,
    tests::{audio, cut, feed, header, picture},
};
use super::*;
use std::{path::Path, time::Duration};

fn buffer(base: u32) -> (Buffer, Receiver<Cut>) {
    let mut b = Buffer::default();
    b.enable(10).unwrap();
    feed(&mut b, base, 12);
    let mut snapshot = cut(Path::new("."));
    snapshot.window = b.window.clone();
    let (plan, rx) = Plan::new(snapshot, 2).unwrap();
    assert_eq!(plan.before_ms, 7960);
    assert_eq!(plan.remaining(), 2000);
    b.postroll = Some(plan);
    (b, rx)
}

#[test]
fn postroll_pins_the_trigger_across_ring_eviction_and_timestamp_rollover() {
    for base in [0, u32::MAX - 12500] {
        let (mut b, rx) = buffer(base);
        let mut a = (12000u32 * 48).div_ceil(1024);
        let h = header();
        for i in 300..350 {
            let key = i % 25 == 0;
            let t = i * 40;
            b.push(&h, &picture(base.wrapping_add(t), key), key);
            while a * 1024 / 48 < t + 40 {
                b.push(&h, &audio(base.wrapping_add(a * 1024 / 48)), false);
                a += 1;
            }
        }
        assert!(rx.try_recv().is_err());
        let plan = b.postroll.as_ref().unwrap();
        assert_eq!(plan.remaining(), 0);
        assert!(plan.audio_until.is_some());
        // Late AAC may follow another video frame. That frame belongs to
        // the live buffer only, never the already selected ending.
        b.push(&h, &picture(base.wrapping_add(14000), true), true);
        b.push(&h, &audio(base.wrapping_add(a * 1024 / 48)), false);
        let saved = rx.try_recv().unwrap();
        assert_eq!(saved.window.video.len(), 250);
        assert!(saved.window.video[0].key);
        assert_eq!(saved.window.video[0].ts, base.wrapping_add(4000));
        assert_eq!(saved.window.video[249].ts, base.wrapping_add(13960));
        assert_eq!(b.window.video.back().unwrap().ts, base.wrapping_add(14000));
        assert!(b.postroll.is_none() && b.window.ready());
    }
}

#[test]
fn postroll_never_splices_resets_or_evicts_the_requested_moment() {
    for cause in [
        "codec", "expired", "pause", "disabled", "capacity", "clock", "discard",
    ] {
        let (mut b, rx) = buffer(0);
        let mut h = header();
        let version = b.revision;
        match cause {
            "codec" => {
                h.audio = Some(bytes::Bytes::from_static(&[0xaf, 0, 0x12, 0x10]));
                b.push(&h, &picture(12000, true), true);
            }
            "expired" => {
                b.window.recent = Some(Instant::now() - Duration::from_secs(4));
                b.expire();
            }
            "pause" => b.reset(),
            "disabled" => b.disable(),
            "capacity" => {
                b.postroll.as_mut().unwrap().cut.window.bytes = MAX_BYTES;
                b.push(&h, &picture(12000, true), true);
            }
            "clock" => b.push(&h, &picture(1234, true), true),
            _ => b.push(&h, &picture(14800, true), true),
        }
        assert!(b.revision > version && b.postroll.is_none(), "{cause}");
        assert!(b.notice.is_some());
        assert!(matches!(
            rx.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
    }
    for n in [0, 1, 3, 10, 15, 30, u32::MAX] {
        assert!(Plan::new(cut(Path::new(".")), n).is_err());
    }
}

#[test]
fn postroll_cancel_keeps_the_previous_number_and_the_live_buffer() {
    use orange_sessions::{Journal, Launch};
    let tmp = tempfile::tempdir().unwrap();
    let launch = Launch {
        id: "b".repeat(32),
        room_id: 2,
        revision: 1,
        title: "test".into(),
        actor_key: String::new(),
    };
    let mut journal = Journal::begin(tmp.path(), &launch, "external", "", &[]).unwrap();
    let recorder = Recorder::new(Some(journal.reporter()));
    recorder.start(cut(tmp.path()).spec).unwrap();
    let request = |revision, operation| Request {
        run: 1,
        revision,
        operation,
        seen_ms: journal.reporter().elapsed_ms(),
    };
    let h = header();
    for i in 0..5 {
        recorder.send(None, &h, &picture(i * 40, i == 0));
        recorder.send(None, &h, &audio(i * 40));
    }
    let until = Instant::now() + Duration::from_secs(5);
    while !recorder.status()["segment_video_ms"].is_u64() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    let rev = recorder
        .replay(request(0, Operation::Enable { seconds: 10 }))
        .unwrap();
    // Use a complete packet fixture while retaining a running recorder.
    feed(
        &mut recorder.job.lock().unwrap().as_mut().unwrap().replay,
        200,
        2,
    );
    let arm = request(rev, Operation::SaveAfter { seconds: 2 });
    let pending = recorder.replay(arm).unwrap();
    assert!(recorder.replay(arm).is_err());
    assert!(recorder.replay(request(pending, Operation::Save)).is_err());
    let s = recorder.status();
    assert_eq!(s["replay"]["collecting"]["after_ms"], 2000);
    assert_eq!(s["replay"]["count"], 0);
    let cancel = request(pending, Operation::CancelAfter);
    let next = recorder.replay(cancel).unwrap();
    assert!(recorder.replay(cancel).is_err());
    recorder.saves.lock().unwrap().finish();
    let state = recorder.status();
    assert_eq!(state["replay"]["count"], 0);
    assert_eq!(state["replay"]["ready"], true);
    assert_eq!(state["replay"]["notice"], CANCELLED);
    recorder
        .replay(request(next, Operation::SaveAfter { seconds: 2 }))
        .unwrap();
    assert!(recorder.finish());
    journal.close("operator_stop").unwrap();
    let log = orange_sessions::record(tmp.path(), 2, &launch.id).unwrap();
    assert!(log.saved_clips.is_empty());
}

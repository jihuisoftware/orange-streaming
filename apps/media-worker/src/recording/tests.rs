use super::*;
use crate::rtmp::Feed;
mod deferred;
use bytes::Bytes;
use std::time::Duration;

// Test-only I/O faults. No runtime configuration in the shipping worker.
#[derive(Default)]
pub(super) struct Injection {
    pub stall: std::sync::atomic::AtomicBool,
    pub fail_nth_write: AtomicUsize,
    pub partial: bool,
    pub low: bool,
}
impl Injection {
    pub(super) fn write(
        &self,
        shared: &Shared,
        file: &mut std::fs::File,
        buf: &[u8],
    ) -> std::io::Result<()> {
        use std::io::Write;
        if !buf.is_empty()
            && self
                .fail_nth_write
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
                == Ok(1)
        {
            file.write_all(&buf[..buf.len() / 2])?;
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        if !buf.is_empty() && shared.progress.lock().unwrap().duration_ms >= 2600 {
            if self.stall.swap(false, Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(3500));
            }
            if self.partial {
                file.write_all(&buf[..buf.len() / 2])?;
                return Err(std::io::ErrorKind::StorageFull.into());
            }
        }
        file.write_all(buf)
    }
    pub(super) fn free(&self, shared: &Shared, actual: Option<u64>) -> Option<u64> {
        if self.low && shared.progress.lock().unwrap().duration_ms >= 2400 {
            Some(48 * MIB)
        } else {
            actual
        }
    }
}

#[tokio::test]
async fn recorder_deadline_is_revision_checked_and_never_crosses_runs() {
    use orange_program::end_timer::{Change, Edit, RecordingEdit};
    let tmp = tempfile::tempdir().unwrap();
    let recorder = Recorder::default();
    let edit = |run, expected, change| RecordingEdit {
        run,
        timer: Edit { expected, change },
    };
    let arm = |run, expected, seconds| edit(run, expected, Change::Arm { seconds });
    assert!(recorder.set_timer(arm(0, 0, 2)).is_err());
    recorder.start(spec(tmp.path())).unwrap();
    assert!(recorder.status().get("stop_timer").is_none());
    assert_eq!(recorder.control_status(true)["stop_timer"]["revision"], 0);
    assert!(recorder.set_timer(arm(1, 0, 0)).is_err());
    assert!(recorder.set_timer(arm(1, 0, u32::MAX)).is_err());
    assert!(recorder.set_timer(edit(1, 0, Change::Cancel)).is_err());
    assert_eq!(recorder.set_timer(arm(1, 0, 1)), Ok(1));
    assert!(recorder.set_timer(arm(1, 0, 9)).is_err());
    assert_eq!(recorder.set_timer(edit(1, 1, Change::Cancel)), Ok(2));
    assert!(recorder.control_status(true)["stop_timer"]["remaining_ms"].is_null());
    assert_eq!(recorder.set_timer(arm(1, 2, 1)), Ok(3));
    recorder.stop_if(Some(1)).unwrap();
    for _ in 0..100 {
        if recorder.status()["state"] == "stopped" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    recorder.start_if(spec(tmp.path()), Some(1)).unwrap();
    assert_eq!(recorder.control_status(true)["stop_timer"]["revision"], 0);
    assert!(recorder.set_timer(arm(1, 0, 1)).is_err());
    assert_eq!(recorder.set_timer(arm(2, 0, 12)), Ok(1));
    recorder.pause_if(true, Some(2)).unwrap();
    let update = async {
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        assert_eq!(recorder.set_timer(arm(2, 1, 1)), Ok(2));
    };
    let start = std::time::Instant::now();
    let (_, done) = tokio::join!(
        update,
        tokio::time::timeout(std::time::Duration::from_secs(4), recorder.wait_for_timer())
    );
    done.unwrap();
    assert!(start.elapsed() >= std::time::Duration::from_secs(1));
    let r = recorder.control_status(true);
    assert_eq!(r["run"], 2);
    assert_eq!(r["timer_elapsed"], true);
    assert!(r.get("stop_timer").is_none());
    assert!(recorder.set_timer(arm(2, 2, 2)).is_err());
    assert!(recorder.finish());
}

fn spec(dir: &std::path::Path) -> Recording {
    Recording {
        clean: false,
        reserve_mib: orange_program::recording::MIN_RESERVE_MIB,
        keep_recent: None,
        container: Default::default(),
        directory: dir.into(),
        canvas: Some(Canvas::Portrait),
        segment_seconds: 2,
    }
}
#[test]
fn clean_view_never_uses_a_network_frame_after_a_private_encoder_fault() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = spec(dir.path());
    r.clean = true;
    let recorder = Arc::new(Recorder::default());
    recorder.start(r.clone()).unwrap();
    let mut feed = Feed::new(recorder.clone(), r.canvas);
    feed.publish_only();
    let (_, mut rx) = feed.subscribe();
    headers(&feed);
    feed.native_picture(packet(true, 0), 0, &[0; 1920]).unwrap();
    feed.audio(
        &[],
        Some(&[Message::Audio(0, Bytes::from_static(&[0xaf, 1, 2]))]),
    )
    .unwrap();
    assert_eq!(recorder.status()["peak_queued_packets"], 0);
    feed.recording_video_failed();
    assert_eq!(recorder.status()["fault"], "video");
    assert_eq!(recorder.status()["can_restart"], false);
    assert!(recorder.start(r).is_err());
    feed.native_picture(packet(true, 40), 1920, &[0; 1920])
        .unwrap();
    let mut times = vec![];
    while let Ok(value) = rx.try_recv() {
        if let Message::Video(t, data) = value.message
            && data[1] == 1
        {
            times.push(t);
        }
    }
    assert_eq!(times, [0, 40]);
    recorder.stop();
}

fn packet(key: bool, ts: u32) -> Message {
    Message::Video(
        ts,
        Bytes::from(vec![if key { 0x17 } else { 0x27 }, 1, 0, 0, 0, 1]),
    )
}
fn headers(feed: &Feed) {
    feed.send(Message::Video(
        0,
        Bytes::from_static(&[0x17, 0, 0, 0, 0, 1]),
    ))
    .unwrap();
    feed.send(Message::Audio(
        0,
        Bytes::from_static(&[0xaf, 0, 0x11, 0x88]),
    ))
    .unwrap();
}
fn tags(bytes: &[u8]) -> Vec<(u8, u32, u8)> {
    assert_eq!(&bytes[..13], b"FLV\x01\x05\0\0\0\x09\0\0\0\0");
    let mut src = &bytes[13..];
    let mut result = vec![];
    while !src.is_empty() {
        let len = u32::from_be_bytes([0, src[1], src[2], src[3]]) as usize;
        let ts = u32::from_be_bytes([src[7], src[4], src[5], src[6]]);
        assert_eq!(
            u32::from_be_bytes(src[11 + len..15 + len].try_into().unwrap()) as usize,
            len + 11
        );
        result.push((src[0], ts, src[12]));
        src = &src[len + 15..];
    }
    result
}

#[test]
fn private_audio_never_reaches_network_and_encoder_failure_never_substitutes_stream_audio() {
    let dir = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let feed = Feed::new(recorder.clone(), Some(Canvas::Portrait));
    headers(&feed);
    recorder.start(spec(dir.path())).unwrap();
    feed.send(packet(true, 0)).unwrap();
    let (_, mut network) = feed.subscribe();
    let public = Message::Audio(21, Bytes::from_static(b"\xaf\x01network-only"));
    let private = Message::Audio(21, Bytes::from_static(b"\xaf\x01recording-only"));
    feed.audio(std::slice::from_ref(&public), Some(&[private]))
        .unwrap();
    recorder.audio_failed(1);
    assert_eq!(recorder.status()["state"], "failed");
    feed.audio(&[public], Some(&[])).unwrap();
    for _ in 0..2 {
        let Message::Audio(_, payload) = network.try_recv().unwrap().message else {
            panic!("expected network audio")
        };
        assert_eq!(&payload[2..], b"network-only");
    }
    assert!(network.try_recv().is_err());
    recorder.finish();
    let file = std::fs::read_dir(dir.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let contents = std::fs::read(file).unwrap();
    let contains = |marker: &[u8]| contents.windows(marker.len()).any(|b| b == marker);
    assert!(contains(b"recording-only"));
    assert!(!contains(b"network-only"));
}

#[test]
fn bookmarks_follow_the_active_video_clock_across_delayed_audio_and_disconnection() {
    use orange_sessions::{
        Journal, Launch,
        marks::{Category, Request},
    };
    let tmp = tempfile::tempdir().unwrap();
    let s = Launch {
        id: "d".repeat(32),
        room_id: 1,
        revision: 1,
        title: "marker".into(),
        actor_key: String::new(),
    };
    let mut journal = Journal::begin(tmp.path(), &s, "scene", "", &[]).unwrap();
    let recorder = Arc::new(Recorder::new(Some(journal.reporter())));
    let feed = Feed::new(recorder.clone(), Some(Canvas::Portrait));
    headers(&feed);
    recorder.start(spec(tmp.path())).unwrap();
    let mark = |version, part| {
        recorder.bookmark(Request {
            run: 1,
            part,
            version,
            seen_ms: 0,
            category: Category::Highlight,
            note: "private mark".into(),
        })
    };
    let wait = |part: u32, at: u64| {
        let limit = Instant::now() + Duration::from_secs(4);
        loop {
            let v = recorder.status();
            assert!(!v.to_string().contains("private mark"));
            if v["parts"] == part && v["segment_video_ms"] == at && v["bookmarks"]["ready"] == true
            {
                break;
            }
            assert!(Instant::now() < limit, "{v}");
            thread::sleep(Duration::from_millis(5));
        }
    };
    assert!(mark(0, 1).is_err());
    feed.send(packet(true, 700)).unwrap();
    // A reference picture reaches 200 ms, then a B picture at 160 ms.
    feed.send(Message::Video(
        820,
        Bytes::from_static(&[0x27, 1, 0, 0, 80, 1]),
    ))
    .unwrap();
    feed.send(packet(false, 860)).unwrap();
    feed.send(Message::Audio(1060, Bytes::from_static(&[0xaf, 1, 0])))
        .unwrap();
    wait(1, 200);
    assert_eq!(mark(0, 1), Ok(1));
    assert!(mark(0, 1).is_err());
    wait(1, 200);
    feed.send(packet(true, 2720)).unwrap();
    feed.send(Message::Audio(2710, Bytes::from_static(&[0xaf, 1, 1])))
        .unwrap();
    feed.send(packet(false, 2800)).unwrap();
    wait(2, 80);
    assert_eq!(mark(1, 1), Err("recording segment changed"));
    assert_eq!(mark(1, 2), Ok(2));
    recorder.disconnected();
    assert!(mark(2, 2).is_err());
    feed.send(packet(true, 0)).unwrap();
    feed.send(packet(false, 40)).unwrap();
    wait(3, 40);
    assert_eq!(mark(2, 3), Ok(3));
    recorder.pause(true).unwrap();
    assert!(mark(3, 3).is_err());
    recorder.finish();
    journal.close("operator_stop").unwrap();
    let record = orange_sessions::record(tmp.path(), 1, &s.id).unwrap();
    let marks = record
        .recording_marks
        .iter()
        .rev()
        .map(|m| (m.part, m.at_ms))
        .collect::<Vec<_>>();
    assert_eq!(marks, [(1, 200), (2, 80), (3, 40)]);
    for m in &record.recording_marks {
        assert_eq!(m.path, record.recordings[m.part as usize - 1].path);
    }
}

#[test]
fn independent_parts_start_at_keyframes_and_preserve_timestamps() {
    let dir = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let feed = Feed::new(recorder.clone(), Some(Canvas::Portrait));
    let other = Feed::new(recorder.clone(), Some(Canvas::Landscape));
    headers(&feed);
    headers(&other);
    recorder.start(spec(dir.path())).unwrap();
    assert!(recorder.start(spec(dir.path())).is_err());
    other.send(packet(true, 5)).unwrap();
    feed.send(packet(false, 300)).unwrap();
    feed.send(packet(true, 1000)).unwrap();
    feed.send(Message::Audio(990, Bytes::from_static(&[0xaf, 1, 0])))
        .unwrap();
    feed.send(Message::Audio(1021, Bytes::from_static(&[0xaf, 1, 0])))
        .unwrap();
    feed.send(packet(false, 3000)).unwrap();
    feed.send(packet(true, 3040)).unwrap();
    feed.send(Message::Audio(3020, Bytes::from_static(&[0xaf, 1, 1])))
        .unwrap();
    feed.send(Message::Audio(3041, Bytes::from_static(&[0xaf, 1, 2])))
        .unwrap();
    recorder.pause(true).unwrap();
    feed.send(packet(true, 4000)).unwrap();
    recorder.pause(false).unwrap();
    feed.send(packet(false, 5900)).unwrap();
    feed.send(packet(true, 6000)).unwrap();
    recorder.finish();
    let mut files = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|r| r.unwrap().path())
        .collect::<Vec<_>>();
    files.sort();
    assert_eq!(files.len(), 3);
    for (i, path) in files.iter().enumerate() {
        let mut expected = vec![(9, 0, 0), (8, 0, 0), (9, 0, 1)];
        if i == 0 {
            expected.extend([(8, 21, 1), (9, 2000, 1), (8, 2020, 1)]);
        } else if i == 1 {
            expected.push((8, 1, 1));
        }
        assert_eq!(tags(&std::fs::read(path).unwrap()), expected);
    }
}

#[test]
fn pause_is_not_reported_complete_until_the_writer_crosses_its_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let r = Recorder::default();
    let config = spec(dir.path());
    let (tx, rx) = mpsc::sync_channel(MAX_PACKETS);
    let shared = Arc::new(Shared::default());
    let (release, gate) = mpsc::channel();
    let reader = shared.clone();
    let settings = config.clone();
    let thread = thread::spawn(move || {
        if gate.recv_timeout(Duration::from_secs(5)).is_ok() {
            writer::run(&settings, &reader, &rx).unwrap();
        }
    });
    *r.job.lock().unwrap() = Some(Job {
        window_closed: None,
        cutoff: None,
        stop_timer: Default::default(),
        timer_elapsed: false,
        monitor_epoch: 1,
        replay: Default::default(),
        spec: config,
        tail: Default::default(),
        tx: Some(tx),
        shared: shared.clone(),
        thread,
        paused: false,
    });
    r.pause(true).unwrap();
    assert_eq!(r.status()["state"], "pausing");
    assert_eq!(r.status()["queued_bytes"], 0);
    r.pause(false).unwrap();
    r.pause(true).unwrap();
    r.pause(true).unwrap();
    assert_eq!(shared.progress.lock().unwrap().pending_pauses, 2);
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(4);
    while r.status()["state"] != "paused" {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(4));
    }
    assert_eq!(shared.progress.lock().unwrap().pending_pauses, 0);
    assert!(r.finish());
}

#[test]
fn only_matching_accepted_native_pictures_contribute_to_the_cut() {
    let dir = tempfile::tempdir().unwrap();
    let r = Recorder::default();
    r.start(spec(dir.path())).unwrap();
    let picture = Message::Video(40, bytes::Bytes::from_static(&[0x27, 1, 0, 0, 0, 7]));
    let headers = Headers::default();
    let pcm = [1400; 1920];
    let size = || r.job.lock().unwrap().as_ref().unwrap().tail.size();
    r.send_frame(
        Some(Canvas::Landscape),
        &headers,
        &picture,
        Some((1920, &pcm)),
    );
    assert_eq!(size(), 0);
    r.send_frame(
        Some(Canvas::Portrait),
        &headers,
        &picture,
        Some((9600, &pcm)),
    );
    assert_eq!(size(), 0);
    r.send_frame(
        Some(Canvas::Portrait),
        &headers,
        &picture,
        Some((1920, &pcm)),
    );
    assert_eq!(size(), (1920 + 896) * 2);
    r.pause(true).unwrap();
    assert_eq!(size(), 0);
    r.send_frame(
        Some(Canvas::Portrait),
        &headers,
        &picture,
        Some((1920, &pcm)),
    );
    assert_eq!(size(), 0);
    assert!(r.finish());
}

#[test]
fn stalled_writer_has_a_hard_limit_and_does_not_block_other_subscribers() {
    let dir = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let (tx, rx) = mpsc::sync_channel(MAX_PACKETS);
    let shared = Arc::new(Shared::default());
    // This consumer never reads the queue until its sender disconnects.
    let (release, gate) = mpsc::channel();
    let thread = thread::spawn(move || {
        let _ = gate.recv_timeout(Duration::from_secs(3));
        drop(rx);
    });
    *recorder.job.lock().unwrap() = Some(Job {
        window_closed: None,
        cutoff: None,
        stop_timer: Default::default(),
        timer_elapsed: false,
        monitor_epoch: 1,
        replay: Default::default(),
        tail: Default::default(),
        spec: spec(dir.path()),
        tx: Some(tx),
        shared,
        thread,
        paused: false,
    });
    let feed = Feed::new(recorder.clone(), Some(Canvas::Portrait));
    let (_, mut healthy) = feed.subscribe();
    let mut large = vec![0; 1024 * 1024];
    large[..2].copy_from_slice(&[0x27, 1]);
    let packet = Message::Video(0, large.into());
    for _ in 0..64 {
        feed.send(packet.clone()).unwrap();
        assert!(healthy.try_recv().is_ok());
    }
    let status = recorder.status();
    assert_eq!(status["state"], "failed");
    assert_eq!(status["queued_bytes"], MAX_BYTES);
    assert_eq!(status["fault"], "queue_bytes");
    assert_eq!(status["peak_queued_packets"], 16);
    assert_eq!(status["peak_queued_bytes"], MAX_BYTES);
    release.send(()).unwrap();
    recorder.finish();
}

#[cfg(windows)]
mod pressure;
mod split;

#[test]
fn stale_confirmation_cannot_stop_a_new_recording_in_the_same_room() {
    let dir = tempfile::tempdir().unwrap();
    let r = Recorder::default();
    r.start_if(spec(dir.path()), Some(0)).unwrap();
    r.stop_if(Some(1)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while r.status()["can_restart"] != true {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    r.start_if(spec(dir.path()), Some(1)).unwrap();
    r.audio_failed(1);
    assert_eq!(r.armed_run(), Some(2));
    assert_eq!(r.stop_if(Some(1)), Err("recording changed"));
    assert_eq!(r.pause_if(true, Some(1)), Err("recording changed"));
    assert_eq!(
        r.start_if(spec(dir.path()), Some(1)),
        Err("recording changed")
    );
    assert!(r.armed());
    assert_eq!(r.status()["run"], 2);
    r.finish();
}

fn expire_before_wakeup(recorder: &Recorder) {
    let old = Instant::now() - Duration::from_secs(2);
    recorder
        .job
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .stop_timer
        .edit(
            orange_program::end_timer::Edit {
                expected: 0,
                change: orange_program::end_timer::Change::Arm { seconds: 1 },
            },
            old,
        )
        .unwrap();
}

#[test]
fn deadline_wins_over_a_delayed_manual_stop_or_resume_before_the_timer_task_wakes() {
    for manual_stop in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let recorder = Recorder::default();
        recorder.start(spec(dir.path())).unwrap();
        recorder.pause(true).unwrap();
        expire_before_wakeup(&recorder);
        if manual_stop {
            recorder.stop_if(Some(1)).unwrap();
        } else {
            assert!(recorder.pause_if(false, Some(1)).is_err());
        }
        assert_eq!(recorder.control_status(true)["timer_elapsed"], true);
        assert!(!recorder.armed());
        assert!(recorder.finish());
    }
}

#[test]
fn late_private_audio_failure_cannot_change_a_closed_recording() {
    let dir = tempfile::tempdir().unwrap();
    let recorder = Recorder::default();
    recorder.start(spec(dir.path())).unwrap();
    recorder.stop_if(Some(1)).unwrap();
    recorder.audio_failed(1);
    assert!(recorder.status()["fault"].is_null());
    assert!(recorder.finish());
}

#[test]
fn late_cancellation_settles_only_the_requested_run() {
    let dir = tempfile::tempdir().unwrap();
    let recorder = Recorder::default();
    recorder.start(spec(dir.path())).unwrap();
    expire_before_wakeup(&recorder);
    assert_eq!(recorder.stop_if(Some(0)), Err("recording changed"));
    assert!(recorder.armed());
    assert!(
        recorder
            .set_timer(orange_program::end_timer::RecordingEdit {
                run: 1,
                timer: orange_program::end_timer::Edit {
                    expected: 1,
                    change: orange_program::end_timer::Change::Cancel
                }
            })
            .is_err()
    );
    assert_eq!(recorder.control_status(true)["timer_elapsed"], true);
    assert!(!recorder.armed());
    assert!(recorder.finish());
}

#[test]
fn first_packet_after_expiry_closes_the_writer_before_accepting_more_media() {
    let dir = tempfile::tempdir().unwrap();
    let recorder = Recorder::default();
    recorder.start(spec(dir.path())).unwrap();
    expire_before_wakeup(&recorder);
    recorder.send(
        Some(Canvas::Portrait),
        &Headers::default(),
        &packet(true, 0),
    );
    let status = recorder.control_status(true);
    assert_eq!(status["timer_elapsed"], true);
    assert_eq!(status["peak_queued_packets"], 0);
    assert!(recorder.finish());
}

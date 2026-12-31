use super::*;
use orange_program::recording::{Container, MIB, recovery};
use orange_sessions::{Journal, Launch};
use std::fs;
const AVC: &[u8] = &[
    0x17, 0, 0, 0, 0, 1, 0x42, 0xc0, 0x1f, 0xff, 0xe1, 0, 26, 0x67, 0x42, 0xc0, 0x1f, 0x95, 0xa0,
    0x2d, 0x02, 0x86, 0xc0, 0x44, 0, 0, 3, 0, 4, 0, 0, 3, 0, 0xf0, 0x36, 0x82, 0x21, 0x1a, 0x80, 1,
    0, 4, 0x68, 0xce, 0x3c, 0x80,
];
pub(super) fn header() -> Headers {
    Headers {
        video: Some(Bytes::from_static(AVC)),
        audio: Some(Bytes::from_static(&[0xaf, 0, 0x11, 0x88])),
        metadata: None,
    }
}
pub(super) fn picture(t: u32, key: bool) -> Message {
    let data = if key {
        [0x17, 1, 0, 0, 0, 0, 0, 0, 2, 0x65, 1]
    } else {
        [0x27, 1, 0, 0, 0, 0, 0, 0, 2, 0x41, 1]
    };
    Message::Video(t, Bytes::copy_from_slice(&data))
}
pub(super) fn audio(t: u32) -> Message {
    Message::Audio(t, Bytes::from_static(&[0xaf, 1, 3, 4]))
}
pub(super) fn feed(buffer: &mut Buffer, start: u32, seconds: u32) {
    let headers = header();
    let mut a = 0;
    for i in 0..seconds * 25 {
        let t = i * 40;
        let key = i % 25 == 0;
        buffer.push(&headers, &picture(start.wrapping_add(t), key), key);
        while a * 1024 / 48 < t + 40 {
            buffer.push(&headers, &audio(start.wrapping_add(a * 1024 / 48)), false);
            a += 1;
        }
    }
}
pub(super) fn cut(dir: &std::path::Path) -> Cut {
    let mut buffer = Buffer::default();
    buffer.enable(10).unwrap();
    feed(&mut buffer, u32::MAX - 300, 2);
    Cut {
        window: buffer.window,
        tail: Default::default(),
        spec: Recording {
            clean: false,
            container: Container::Flv,
            canvas: None,
            reserve_mib: 64,
            keep_recent: None,
            segment_seconds: 4,
            directory: dir.into(),
        },
        run: 2,
        number: 1,
        seconds: 10,
    }
}

#[test]
fn opt_in_only_and_wraparound_leaves_a_bounded_keyframe_aligned_suffix() {
    let mut b = Buffer::default();
    feed(&mut b, 0, 1);
    assert_eq!(b.window.len(), 0);
    assert!(b.enable(25).is_err());
    b.enable(10).unwrap();
    let h = header();
    b.push(&h, &picture(50, false), false);
    b.push(&h, &audio(70), false);
    assert_eq!(b.window.len(), 0);
    let base = u32::MAX - 8500;
    feed(&mut b, base, 13);
    let w = &b.window;
    assert!(w.ready() && w.video.front().unwrap().key);
    assert_eq!(w.video.len(), 250);
    assert_eq!(w.span(), 9960);
    assert_eq!(w.video[0].ts, base.wrapping_add(3000));
    assert!((w.audio[0].ts.wrapping_sub(w.video[0].ts)) < 22);
    assert_eq!(w.bytes, w.video.len() * 11 + w.audio.len() * 4);
    let frozen = w.clone();
    b.disable();
    assert!(b.window.video.is_empty() && b.window.audio.is_empty());
    assert_eq!(frozen.video.len(), 250);
}

#[test]
fn config_changes_stalls_and_clock_jumps_cannot_splice_sources() {
    let mut b = Buffer::default();
    b.enable(30).unwrap();
    feed(&mut b, 1000, 2);
    let rev = b.revision;
    let h = header();
    b.push(&h, &picture(2900, false), false);
    assert_eq!(b.window.len(), 0);
    assert!(b.revision > rev);
    feed(&mut b, 50, 1);
    b.push(&h, &picture(9000, true), true);
    assert_eq!(b.window.video.len(), 1);
    assert!(b.window.audio.is_empty());
    b.push(&h, &audio(8990), false);
    assert!(b.window.audio.is_empty());
    b.push(&h, &audio(9010), false);
    let mut other = h.clone();
    other.audio = Some(Bytes::from_static(&[0xaf, 0, 0x12, 0x10]));
    b.push(&other, &picture(9040, false), false);
    assert_eq!(b.window.len(), 0);
    feed(&mut b, 3000, 2);
    b.window.recent = Some(Instant::now() - Duration::from_secs(4));
    assert!(!b.window.ready());
    b.expire();
    assert_eq!(b.window.bytes, 0);
    assert_eq!(b.seconds, 30);
}

#[test]
fn payload_and_packet_caps_never_retain_a_dependent_prefix() {
    let mut b = Buffer::default();
    b.enable(60).unwrap();
    let h = header();
    // Reuse one allocation while testing the aggregate payload limit.
    let big = Bytes::from(vec![1; 2 * 1024 * 1024]);
    for i in 0..33 {
        b.push(&h, &Message::Video(i * 10, big.clone()), i == 0 || i == 24);
    }
    assert_eq!(b.window.video.front().unwrap().ts, 240);
    assert_eq!(b.window.bytes, 18 * 1024 * 1024);
    b.reset();
    for i in 0..=MAX_PACKETS {
        b.push(&h, &picture(i as u32, i == 0), i == 0);
    }
    assert_eq!(b.window.len(), 0);
    b.push(&h, &picture(9000, false), false);
    assert_eq!(b.window.bytes, 0);
}

#[cfg(windows)]
#[test]
fn deep_replay_directory_keeps_the_displayed_path_and_storage_checks() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp
        .path()
        .join("recorded scenes".repeat(10))
        .join("long replay path".repeat(9));
    fs::create_dir_all(&root).unwrap();
    let request = cut(&root);
    assert!(orange_sessions::storage::available(&root).is_some());
    let saved = writer::publish(request, |_| Some(1024 * MIB)).unwrap();
    let file = std::path::Path::new(&saved.path);
    assert_eq!(file.parent(), Some(root.as_path()));
    let info = recovery::inspect(file).unwrap();
    assert!(info.indexed && info.discarded() == 0);
    assert_eq!(info.frames, 50);
    assert_eq!(root.read_dir().unwrap().count(), 1);
}

#[test]
fn reserve_and_container_failures_do_not_publish_partial_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let unrelated = root.join("Orange-Replay-user.mp4");
    fs::write(&unrelated, b"original").unwrap();
    for value in [None, Some(80 * MIB)] {
        assert!(writer::publish(cut(root), |_| value).is_err());
    }
    let mut count = 0;
    assert!(
        writer::publish(cut(root), |_| {
            count += 1;
            Some(if count == 1 { 1024 * MIB } else { 0 })
        })
        .is_err()
    );
    assert_eq!(count, 2);
    let mut broken = cut(root);
    broken.window.video[0].data = Bytes::from_static(&[0x17, 1, 0, 0, 0, 0]);
    assert!(writer::publish(broken, |_| Some(1024 * MIB)).is_err());
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    assert_eq!(fs::read(unrelated).unwrap(), b"original");
    let clip = writer::publish(cut(root), |_| Some(1024 * MIB)).unwrap();
    let info = recovery::inspect(std::path::Path::new(&clip.path)).unwrap();
    assert!(info.indexed && info.discarded() == 0);
    assert_eq!(info.frames, 50);
    assert_eq!(info.timing.video.first_pts_us, Some(0));
    assert!(info.timing.tail_us().unwrap().abs() <= 22000);
}

#[test]
fn shortened_external_audio_trims_in_decode_order_without_dropping_a_required_reference() {
    let dir = tempfile::tempdir().unwrap();
    let mut source = cut(dir.path());
    let base = source.window.video[0].ts;
    // Simulate two reordered groups and a delayed incoming audio track.
    // Retain only frames preceding the first out-of-range reference.
    for (i, p) in source.window.video.iter_mut().enumerate() {
        let offset = match i {
            0 => 80,
            1 => 160,
            2 | 3 => 40,
            _ => 80,
        };
        let mut data = p.data.to_vec();
        data[4] = offset;
        p.data = data.into();
    }
    source
        .window
        .audio
        .retain(|p| p.ts.wrapping_sub(base) < 1750);
    let c = writer::publish(source, |_| Some(1024 * MIB)).unwrap();
    let info = recovery::inspect(std::path::Path::new(&c.path)).unwrap();
    assert!(info.frames < 50 && info.frames > 33);
    assert_eq!(info.timing.video.first_pts_us, Some(80000));
    assert!(info.timing.audio.first_pts_us.unwrap() >= 80000);
    assert!((-3000..=24333).contains(&info.timing.tail_us().unwrap()));
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_busy_export_isolated_from_admission_and_shutdown_drains_the_accepted_cut() {
    use std::sync::mpsc;
    let dir = tempfile::tempdir().unwrap();
    let launch = Launch {
        id: "d".repeat(32),
        room_id: 5,
        revision: 1,
        title: "local".into(),
        actor_key: String::new(),
    };
    let mut journal = Journal::begin(dir.path(), &launch, "external", "", &[]).unwrap();
    let recorder = Recorder::new(Some(journal.reporter()));
    recorder.start(cut(dir.path()).spec).unwrap();
    let h = header();
    let submit = |start: u32, frames: u32| {
        let mut audio_index = 0;
        for i in 0..frames {
            recorder.send(None, &h, &picture(start + i * 40, i == 0));
            while audio_index * 1024 / 48 < (i + 1) * 40 {
                recorder.send(None, &h, &audio(start + audio_index * 1024 / 48));
                audio_index += 1;
            }
        }
    };
    let wait_for_video = |ts: u64| {
        let deadline = Instant::now() + Duration::from_secs(3);
        while recorder.status()["segment_video_ms"] != ts {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
    };
    let request = |revision, operation| Request {
        run: 1,
        revision,
        operation,
        seen_ms: journal.reporter().elapsed_ms(),
    };
    submit(0, 5);
    wait_for_video(160);
    let version = recorder
        .replay(request(0, Operation::Enable { seconds: 10 }))
        .unwrap();
    submit(200, 25);
    wait_for_video(1160);
    let (tx, rx) = mpsc::channel();
    recorder.saves.lock().unwrap().pending = Some(thread::spawn(move || {
        rx.recv_timeout(Duration::from_secs(4)).unwrap();
        Some(Err("simulated write failure"))
    }));
    assert_eq!(
        recorder.replay(request(version, Operation::Save)),
        Err(BUSY)
    );
    submit(1200, 5);
    wait_for_video(1360);
    tx.send(()).unwrap();
    recorder.saves.lock().unwrap().finish();
    assert_eq!(recorder.status()["state"], "recording");
    let saved = recorder.replay(request(version, Operation::Save)).unwrap();
    recorder.replay(request(saved, Operation::Disable)).unwrap();
    submit(1400, 5);
    assert!(recorder.finish());
    journal.close("operator_stop").unwrap();
    let record = orange_sessions::record(dir.path(), launch.room_id, &launch.id).unwrap();
    assert_eq!(record.saved_clips.len(), 1);
    assert_eq!(record.saved_clips[0].frames, 30);
    assert!(record.recordings[0].complete);
    assert_eq!(
        recovery::inspect(std::path::Path::new(&record.recordings[0].path))
            .unwrap()
            .frames,
        40
    );
}

#[test]
fn only_committed_clips_belong_to_their_own_session() {
    let dir = tempfile::tempdir().unwrap();
    let launch = Launch {
        id: "c".repeat(32),
        room_id: 4,
        revision: 1,
        title: "test".into(),
        actor_key: String::new(),
    };
    let mut journal = Journal::begin(dir.path(), &launch, "scene", "", &[]).unwrap();
    let reporter = journal.reporter();
    let c = writer::publish(cut(dir.path()), |_| Some(1024 * MIB)).unwrap();
    let save = || {
        reporter
            .saved_clip(c.clone())
            .unwrap()
            .recv_timeout(Duration::from_secs(4))
            .unwrap()
    };
    assert!(save());
    assert!(!save());
    journal.close("operator_stop").unwrap();
    let record = orange_sessions::record(dir.path(), 4, &launch.id).unwrap();
    assert_eq!(record.saved_clips, [c]);
    assert!(record.recordings.is_empty() && record.copies.is_empty());
    assert!(orange_sessions::record(dir.path(), 5, &launch.id).is_err());
    let mut out = vec![];
    orange_sessions::export(dir.path(), 4, &launch.id, &mut out).unwrap();
    assert!(!String::from_utf8(out).unwrap().contains("Orange-Replay"));
}

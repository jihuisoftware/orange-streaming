use super::*;
use bytes::Bytes;
#[test]
fn recovery_requires_one_current_idr_even_after_timestamp_wrap() {
    let at = (u64::from(u32::MAX) + 41) * 48;
    let key = Message::Video(40, Bytes::from_static(&[0x17, 1, 0, 0, 0, 1]));
    let old = Message::Video(0, Bytes::from_static(&[0x17, 1, 0, 0, 0, 1]));
    let delta = Message::Video(40, Bytes::from_static(&[0x27, 1, 0, 0, 0, 1]));
    let config = Message::Video(40, Bytes::from_static(&[0x17, 0, 0, 0, 0, 1]));
    assert!(recovery_key(std::slice::from_ref(&key), at));
    for invalid in [
        vec![],
        vec![delta],
        vec![config],
        vec![old.clone()],
        vec![old, key],
    ] {
        assert!(!recovery_key(&invalid, at));
    }
}

// The mock codec returns exactly the supplied AVC bytes at 40 ms.
// Block its reply, then test a final drain and each invalidating boundary.
#[test]
fn delayed_picture_is_never_relabelled_or_carried_over_a_cover() {
    use crate::{encode::AudioPackets, recording::Recorder};
    use orange_program::recording::{MIN_RESERVE_MIB, Recording};
    use std::{sync::Arc, time::Duration};
    // Encoder events need the process-wide monitor. Keep it out of
    // parallel tests and verify that the selected child actually ran.
    const CHILD: &str = "ORANGE_TEST_PRIVATE_FRAME_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let child=std::process::Command::new(std::env::current_exe().unwrap())
            .env(CHILD,"1")
            .args(["--exact","--nocapture","native::isolated::tests::delayed_picture_is_never_relabelled_or_carried_over_a_cover"])
            .output().unwrap();
        let log = String::from_utf8_lossy(&child.stderr);
        assert!(
            child.status.success() && log.contains("private frame boundaries verified"),
            "{log}"
        );
        return;
    }
    monitor::init(std::iter::empty(), None, None, false);
    for boundary in ["end", "cover", "clock", "expire", "empty_audio"] {
        let dir = tempfile::tempdir().unwrap();
        let recorder = Arc::new(Recorder::default());
        let canvas = Canvas::Landscape;
        let feed = Feed::new(recorder.clone(), Some(canvas));
        recorder
            .start(Recording {
                canvas: Some(canvas),
                clean: false,
                container: Default::default(),
                directory: dir.path().into(),
                segment_seconds: 60,
                reserve_mib: MIN_RESERVE_MIB,
                keep_recent: None,
            })
            .unwrap();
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
        feed.send(Message::Video(
            0,
            Bytes::from_static(&[0x17, 1, 0, 0, 0, 1]),
        ))
        .unwrap();
        let end = Instant::now() + Duration::from_secs(3);
        while feed.file_permit().is_none() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(2));
        }
        let (codec, started, release) = parallel::Lane::file_test_codec();
        let mut lane = Lane {
            codec,
            canvas,
            role: Role::Recording,
            pending: None,
            permit: None,
            file_waits: 0,
            file_completed: 0,
            blocked: None,
            gap: None,
            missed: 0,
            count: 0,
            last_ms: 0,
            cause: "",
        };
        let mut pixels = b"\x17\x01\0\0\0old-picture".to_vec();
        let sound = AudioPackets {
            stream: vec![Message::Audio(
                42,
                Bytes::from_static(b"\xaf\x01public-sound"),
            )],
            recording: Some(if boundary == "empty_audio" {
                vec![]
            } else {
                vec![Message::Audio(
                    42,
                    Bytes::from_static(b"\xaf\x01file-sound"),
                )]
            }),
        };
        lane.begin(1920, &mut pixels, &feed, false);
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(
            !lane
                .finish(Instant::now(), &feed, 1920, &mut pixels, &[0; 1920], &sound)
                .unwrap()
        );
        assert_eq!(lane.file_waits, 1);
        pixels.fill(88);
        if boundary == "cover" {
            lane.begin(3840, &mut pixels, &feed, true);
        }
        if boundary == "expire" {
            lane.pending.as_mut().unwrap().expire();
        }
        release.send(()).unwrap();
        lane.flush_file(end, &feed, if boundary == "clock" { 5760 } else { 3840 });
        assert!(pixels.iter().all(|&v| v == 88));
        let kept = matches!(boundary, "end" | "empty_audio");
        assert_eq!(lane.file_completed, u64::from(kept), "{boundary}");
        assert_eq!(lane.recovering(), !kept);
        assert!(recorder.finish());
        let path = std::fs::read_dir(dir.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let bytes = std::fs::read(path).unwrap();
        let contains = |s: &[u8]| bytes.windows(s.len()).any(|p| p == s);
        assert_eq!(contains(b"old-picture"), kept);
        assert_eq!(contains(b"file-sound"), boundary == "end");
        assert!(!contains(b"public-sound"));
    }
    eprintln!("private frame boundaries verified");
}

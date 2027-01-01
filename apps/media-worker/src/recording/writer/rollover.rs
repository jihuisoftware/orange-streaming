//! Exercise the interval between a new keyframe and its first matching AAC packet.
use super::*;
use bytes::Bytes;
use orange_program::recording::{MIN_RESERVE_MIB, recovery};

// Same synthetic AVC configuration as the MP4 recovery fixtures.
const AVC: &[u8] = &[
    0x17, 0, 0, 0, 0, 1, 0x42, 0xc0, 0x1f, 0xff, 0xe1, 0, 26, 0x67, 0x42, 0xc0, 0x1f, 0x95, 0xa0,
    0x2d, 0x02, 0x86, 0xc0, 0x44, 0, 0, 3, 0, 4, 0, 0, 3, 0, 0xf0, 0x36, 0x82, 0x21, 0x1a, 0x80, 1,
    0, 4, 0x68, 0xce, 0x3c, 0x80,
];
const IDR: &[u8] = &[0x17, 1, 0, 0, 0, 0, 0, 0, 2, 0x65, 1];

fn frame(t: u32) -> Item {
    Item::Media(
        Message::Video(t, Bytes::from_static(IDR)),
        Some(Box::new(Headers {
            video: Some(Bytes::from_static(AVC)),
            audio: Some(Bytes::from_static(&[0xaf, 0, 0x11, 0x88])),
            metadata: None,
        })),
        None,
        None,
    )
}

fn audio(t: u32) -> Item {
    Item::Media(
        Message::Audio(t, Bytes::from_static(&[0xaf, 1, 1])),
        None,
        None,
        None,
    )
}

fn failure(dir: &std::path::Path, packets: Vec<Item>, keep_recent: Option<u16>) -> Vec<PathBuf> {
    exercise(dir, packets, keep_recent, 0, Fault::Container)
}

fn exercise(
    dir: &std::path::Path,
    packets: Vec<Item>,
    keep_recent: Option<u16>,
    fail_write: usize,
    expected: Fault,
) -> Vec<PathBuf> {
    let spec = Recording {
        clean: false,
        reserve_mib: MIN_RESERVE_MIB,
        keep_recent,
        container: Container::Mp4,
        directory: dir.into(),
        canvas: None,
        segment_seconds: 2,
    };
    let shared = Shared::default();
    shared
        .injection
        .fail_nth_write
        .store(fail_write, Ordering::Relaxed);
    let (tx, rx) = std::sync::mpsc::channel();
    for packet in packets {
        shared
            .queued_bytes
            .fetch_add(packet.size(), Ordering::Relaxed);
        shared.queued_packets.fetch_add(1, Ordering::Relaxed);
        tx.send(packet).unwrap();
    }
    drop(tx);
    assert_eq!(
        run_with_space(&spec, &shared, &rx, |_| Some(128 * 1024 * 1024))
            .unwrap_err()
            .code,
        expected
    );
    let progress = shared.progress.lock().unwrap();
    assert_eq!(progress.failure.unwrap().code, expected);
    assert!(!progress.writing);
    assert_eq!(progress.expired, 0);
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .collect();
    files.sort();
    files
}

fn assert_complete(path: &std::path::Path, audio: u64) {
    let info = recovery::inspect(path).unwrap();
    assert!(info.indexed && info.discarded() == 0);
    assert_eq!((info.frames, info.audio_packets), (1, audio));
}

#[test]
fn relocation_respects_new_reserve_and_rechecks_the_active_volume() {
    for allow in [false, true] {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let spec = Recording {
            clean: false,
            reserve_mib: 64,
            keep_recent: None,
            container: Container::Mp4,
            directory: a.path().into(),
            canvas: None,
            segment_seconds: 60,
        };
        let shared = Shared::default();
        {
            let mut p = shared.progress.lock().unwrap();
            p.move_target = Some(b.path().into());
            p.split.phase = Phase::Queued;
            p.split.from_part = 1;
        }
        let mut boundary = frame(400);
        let Item::Media(_, _, part, _) = &mut boundary else {
            unreachable!()
        };
        *part = Some(1);
        let (tx, rx) = std::sync::mpsc::channel();
        for packet in [
            frame(0),
            audio(21),
            boundary,
            audio(421),
            frame(1800),
            audio(1821),
        ] {
            shared
                .queued_bytes
                .fetch_add(packet.size(), Ordering::Relaxed);
            shared.queued_packets.fetch_add(1, Ordering::Relaxed);
            tx.send(packet).unwrap();
        }
        drop(tx);
        let mut checks = Vec::new();
        run_with_space(&spec, &shared, &rx, |dir| {
            checks.push(dir.to_owned());
            Some(if dir == b.path() && !allow {
                32 * 1024 * 1024
            } else {
                128 * 1024 * 1024
            })
        })
        .unwrap();
        assert_eq!(
            checks,
            [a.path(), b.path(), if allow { b.path() } else { a.path() }]
        );
        let p = shared.progress.lock().unwrap();
        assert!(p.failure.is_none());
        if allow {
            assert_eq!(p.split.phase, Phase::Complete);
            assert_eq!(p.parts, 2);
        } else {
            assert_eq!(p.split.phase, Phase::Refused);
            assert_eq!(p.move_fault, Some(Fault::Reserve));
            assert_eq!(p.parts, 1);
            assert_eq!(std::fs::read_dir(b.path()).unwrap().count(), 0);
        }
        let mut frames = 0;
        for dir in [&a, &b] {
            for path in std::fs::read_dir(dir.path()).unwrap() {
                let info = recovery::inspect(&path.unwrap().path()).unwrap();
                assert!(info.indexed);
                frames += info.frames;
            }
        }
        assert_eq!(frames, 3);
    }
}

#[test]
fn partial_write_does_not_prevent_the_other_file_from_being_indexed() {
    // Writes 1 and 2 are MP4 headers. Write 3 closes the first file,
    // either at a pause or on shutdown while both files are open.
    for (nth, pause) in [(2, false), (3, true), (3, false)] {
        let tmp = tempfile::tempdir().unwrap();
        let mut packets = vec![frame(0), audio(21), frame(2000)];
        if pause {
            packets.push(Item::Boundary);
        }
        let files = exercise(tmp.path(), packets, None, nth, Fault::DiskFull);
        assert_eq!(files.len(), 2);
        let good = usize::from(nth == 3);
        assert_complete(&files[good], u64::from(good == 0));
        assert!(recovery::inspect(&files[1 - good]).is_err());
    }
}

#[test]
fn malformed_next_keyframe_preserves_previous_segment() {
    let tmp = tempfile::tempdir().unwrap();
    let mut next = frame(2000);
    if let Item::Media(Message::Video(_, ref mut payload), _, _, _) = next {
        *payload = Bytes::from_static(&[0x17, 1, 0, 0, 0, 0, 0, 0, 16]);
    }
    let files = failure(tmp.path(), vec![frame(0), audio(21), next], None);
    assert_eq!(files.len(), 2);
    assert_complete(&files[0], 1);
    assert!(recovery::inspect(&files[1]).is_err());
}

#[test]
fn malformed_trailing_audio_preserves_new_segment() {
    let tmp = tempfile::tempdir().unwrap();
    let late = Item::Media(
        Message::Audio(1999, Bytes::from_static(&[0xaf, 1])),
        None,
        None,
        None,
    );
    let files = failure(
        tmp.path(),
        vec![frame(0), audio(21), frame(2000), late],
        None,
    );
    assert_eq!(files.len(), 2);
    assert_complete(&files[1], 0);
    assert!(recovery::inspect(&files[0]).is_err());
}

#[cfg(windows)]
#[test]
fn failed_open_does_not_expire_a_previous_recording() {
    let tmp = tempfile::tempdir().unwrap();
    let mut bad = frame(4000);
    if let Item::Media(_, Some(ref mut headers), _, _) = bad {
        headers.video = Some(Bytes::from_static(&[0x17, 0]));
    }
    let files = failure(
        tmp.path(),
        vec![frame(0), audio(21), frame(2000), audio(2021), bad],
        Some(1),
    );
    assert_eq!(files.len(), 2);
    for file in files {
        assert_complete(&file, 1);
    }
}

#[test]
fn low_space_destination_needs_more_than_the_trigger_level() {
    use orange_program::recording::MIB;
    use orange_program::recording::split::{Plan, Trigger};
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let spec = Recording {
        clean: false,
        reserve_mib: 64,
        keep_recent: None,
        container: Container::Mp4,
        directory: a.path().into(),
        canvas: None,
        segment_seconds: 60,
    };
    let candidate = Recording {
        directory: b.path().into(),
        ..spec.clone()
    };
    let plan = Plan {
        trigger: Trigger::LowSpace { headroom_mib: 64 },
        canonical: b.path().canonicalize().unwrap(),
    };
    for free in [None, Some(128 * MIB), Some(128 * MIB + 1)] {
        let result = destination_space(&spec, &candidate, Some(&plan), &mut |_| free);
        assert_eq!(result.is_ok(), free == Some(128 * MIB + 1));
    }
}

#[test]
fn storage_fault_uses_only_a_newly_admitted_keyframe_and_rechecks_target_space() {
    use crate::recording::split::Armed;
    use orange_program::recording::{
        MIB,
        split::{Plan, Trigger},
    };
    for target_free in [Some(128 * MIB), Some(8 * MIB), None] {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let approved = b.path().canonicalize().unwrap();
        let spec = Recording {
            clean: false,
            reserve_mib: 32,
            keep_recent: None,
            container: Container::Mp4,
            directory: a.path().into(),
            canvas: None,
            segment_seconds: 60,
        };
        let shared = Shared::default();
        {
            let mut p = shared.progress.lock().unwrap();
            p.split.from_part = 1;
            p.split.phase = Phase::Waiting;
            p.move_target = Some(b.path().into());
            p.move_plan = Some(
                Armed::new(
                    Plan {
                        trigger: Trigger::StorageFault,
                        canonical: approved.clone(),
                    },
                    0,
                    32,
                    None,
                )
                .unwrap(),
            );
        }
        let outcome = std::thread::scope(|scope| {
            let (tx, rx) = std::sync::mpsc::channel();
            let send = |item: Item| {
                shared
                    .queued_bytes
                    .fetch_add(item.size(), Ordering::Relaxed);
                shared.queued_packets.fetch_add(1, Ordering::Relaxed);
                tx.send(item).unwrap();
            };
            // A space check on packet three will fail. Packet four is an IDR,
            // but was queued before the error and must never reach the backup.
            for item in [frame(0), audio(21), frame(1200), frame(1440), audio(1461)] {
                send(item);
            }
            let mut first = true;
            let shared_ref = &shared;
            let writer = scope.spawn(move || {
                run_with_space(&spec, shared_ref, &rx, |path| {
                    if path == approved {
                        target_free
                    } else if std::mem::take(&mut first) {
                        Some(128 * MIB)
                    } else {
                        Some(0)
                    }
                })
            });
            let end = std::time::Instant::now() + std::time::Duration::from_secs(4);
            while !shared.progress.lock().unwrap().recovering() {
                assert!(std::time::Instant::now() < end);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let mut key = frame(2000);
            let Item::Media(_, _, tag, _) = &mut key else {
                unreachable!()
            };
            *tag = shared.progress.lock().unwrap().claim_split();
            assert_eq!(*tag, Some(1));
            send(key);
            if target_free == Some(128 * MIB) {
                send(audio(2021));
            }
            drop(tx);
            writer.join().unwrap()
        });
        let p = shared.progress.lock().unwrap();
        let measurement = p.recovery.as_ref().unwrap().report;
        assert_eq!(measurement.cause, Fault::Reserve);
        assert_eq!(measurement.discarded_video, 1);
        let files = std::fs::read_dir(b.path())
            .unwrap()
            .collect::<std::io::Result<Vec<_>>>()
            .unwrap();
        match target_free {
            Some(free) if free >= 32 * MIB => {
                outcome.unwrap();
                assert_eq!(p.parts, 2);
                assert_eq!(p.split.phase, Phase::Complete);
                assert_eq!(files.len(), 1);
                assert_complete(&files[0].path(), 1);
            }
            other => {
                assert_eq!(
                    outcome.unwrap_err().code,
                    if other.is_none() {
                        Fault::SpaceUnknown
                    } else {
                        Fault::Reserve
                    }
                );
                assert!(files.is_empty());
                assert_eq!(p.split.phase, Phase::Failed);
            }
        }
        assert_eq!(shared.queued_packets.load(Ordering::Relaxed), 0);
        assert_eq!(shared.queued_bytes.load(Ordering::Relaxed), 0);
    }
}

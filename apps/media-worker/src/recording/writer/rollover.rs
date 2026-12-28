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
    )
}

fn audio(t: u32) -> Item {
    Item::Media(
        Message::Audio(t, Bytes::from_static(&[0xaf, 1, 1])),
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
        run_with_space(&spec, &shared, &rx, || Some(128 * 1024 * 1024))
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
    if let Item::Media(Message::Video(_, ref mut payload), _, _) = next {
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
    if let Item::Media(_, Some(ref mut headers), _) = bad {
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

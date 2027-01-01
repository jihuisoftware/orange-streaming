use super::*;
use crate::{Journal, Launch, RecordingFile, export, record};
use std::time::Duration;

fn request(version: u32) -> Request {
    Request {
        version,
        seen_ms: 0,
        run: 2,
        part: 1,
        category: Category::Interaction,
        note: "  Private viewer note  ".into(),
    }
}
#[test]
fn mark_limits_and_unknown_fields_are_checked_before_queueing() {
    let mut m = request(LIMIT - 1);
    m.note = "甲".repeat(MAX_NOTE);
    assert!(m.valid());
    m.note.push('a');
    assert!(!m.valid());
    for s in ["x\ny", "x\0", "a\u{202e}b", "\u{2068}"] {
        m.note = s.into();
        assert!(!m.valid());
    }
    assert!(!request(LIMIT).valid());
    let mut v = serde_json::to_value(request(0)).unwrap();
    v["path"] = "unexpected".into();
    assert!(serde_json::from_value::<Request>(v).is_err());
}

#[test]
fn committed_marks_are_local_to_their_recording_and_excluded_from_diagnostics() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let spec = Launch {
        id: "a".repeat(32),
        room_id: 9,
        revision: 2,
        title: "test".into(),
        actor_key: String::new(),
    };
    let mut journal = Journal::begin(root, &spec, "scene", "", &[]).unwrap();
    let history = journal.reporter();
    let path = "private-folder/private-abc.mp4";
    let write = |expired| {
        history.recording(RecordingFile {
            clock: None,
            kept: false,
            path: path.into(),
            canvas: "portrait".into(),
            bytes: 1234,
            duration_ms: 2000,
            complete: true,
            expired,
        })
    };
    let store = |i| {
        history
            .bookmark(request(i), path.into(), 1600)
            .unwrap()
            .recv_timeout(Duration::from_secs(4))
            .unwrap()
    };
    assert!(!store(0));
    write(false);
    assert!(store(0));
    assert!(!store(0));
    // The acknowledgement is observable while the journal is still alive.
    assert_eq!(record(root, 9, &spec.id).unwrap().recording_marks.len(), 1);
    write(true);
    assert!(!store(1));
    journal.close("operator_stop").unwrap();
    assert!(!history.status().0 || history.bookmark(request(1), path.into(), 2000).is_none());
    let r = record(root, 9, &spec.id).unwrap();
    assert_eq!(r.recording_marks.len(), 1);
    let mark = &r.recording_marks[0];
    assert_eq!(mark.note, "Private viewer note");
    assert_eq!(mark.path, path);
    assert_eq!(mark.category, Category::Interaction);
    assert_eq!((mark.run, mark.part, mark.at_ms), (2, 1, 1600));
    assert!(r.recordings[0].expired);
    assert!(record(root, 8, &spec.id).is_err());
    let mut buf = vec![];
    export(root, 9, &spec.id, &mut buf).unwrap();
    let export = String::from_utf8(buf).unwrap();
    for excluded in [
        "Private viewer note",
        "private-folder",
        "private-abc",
        "recording_marks",
    ] {
        assert!(!export.contains(excluded));
    }
    let second = Launch {
        id: "b".repeat(32),
        ..spec
    };
    Journal::begin(root, &second, "scene", "", &[])
        .unwrap()
        .close("operator_stop")
        .unwrap();
    assert!(
        record(root, 9, &second.id)
            .unwrap()
            .recording_marks
            .is_empty()
    );
}

#[test]
fn a_full_journal_declines_the_bookmark_without_waiting() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64},
    };
    let (tx, _rx) = mpsc::sync_channel(1);
    let reporter = Reporter {
        start: std::time::Instant::now(),
        tx,
        lost: Arc::new(AtomicU64::new(0)),
        failed: Arc::new(AtomicBool::new(false)),
    };
    let _pending = reporter.bookmark(request(0), "clip".into(), 4).unwrap();
    assert!(reporter.bookmark(request(1), "clip".into(), 8).is_none());
}

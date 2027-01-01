use super::*;
use serde_json::Value;
use std::time::{Duration, Instant};

fn scan(batch: &mut Batch, parts: &[RecordingFile]) -> Value {
    batch.start(Default::default(), parts);
    let start = Instant::now();
    while batch.running() {
        batch.poll(parts.len());
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(2));
    }
    let json = batch.report(parts.len());
    assert!(!json.contains("private") && !json.contains("path"));
    serde_json::from_str(&json).unwrap()
}

#[test]
fn originals_keep_their_indices_and_failed_files_never_leak_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("private-demo.flv");
    let mut bytes = b"FLV\x01\x05\0\0\0\x09\0\0\0\0".to_vec();
    let mut tag = |kind, ms, p: &[u8]| {
        bytes.extend([kind, 0, 0, p.len() as u8, 0, 0, ms, 0, 0, 0, 0]);
        bytes.extend(p);
        bytes.extend((p.len() as u32 + 11).to_be_bytes());
    };
    tag(9, 0, &[0x17, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7]);
    tag(8, 0, &[0xaf, 0, 0x11, 0x88]);
    for ms in [0, 40, 80, 120] {
        tag(9, ms, &[0x17, 1, 0, 0, 0, 1]);
    }
    for ms in [0, 21, 43, 64, 85, 107, 128, 149] {
        tag(8, ms, &[0xaf, 1, 1]);
    }
    std::fs::write(&source, &bytes).unwrap();
    let part = |path: &Path, expired, complete| RecordingFile {
        clock: None,
        kept: false,
        path: path.to_string_lossy().into_owned(),
        expired,
        complete,
        bytes: bytes.len() as u64,
        canvas: "private".into(),
        duration_ms: 160,
    };
    let mut parts = [
        part(&source, true, true),
        part(&source, false, true),
        part(&tmp.path().join("private-missing.mp4"), false, true),
        part(&source, false, false),
        part(&source, false, true),
    ];
    parts[4].bytes += 1;
    let mut batch = Batch::default();
    let data = scan(&mut batch, &parts);
    assert_eq!(data["complete"], true);
    let rows = data["segments"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0]["status"], "expired");
    assert_eq!(rows[1]["segment"], 2);
    assert_eq!(rows[1]["tail_us"], 10_333);
    assert_eq!(rows[1]["unusual_tail"], false);
    assert_eq!(rows[2]["status"], "unavailable");
    assert_eq!(rows[3]["closed"], false);
    assert_eq!(rows[4]["size_changed"], true);
    batch.only_issues = true;
    assert_eq!(
        (0..5).map(|i| batch.visible(i)).collect::<Vec<_>>(),
        [false, false, true, true, true]
    );
    assert_eq!(std::fs::read(&source).unwrap(), bytes);
}

#[test]
fn cancellation_discards_queued_outcomes_and_does_not_reuse_a_session() {
    let parts = (0..64)
        .map(|_| RecordingFile {
            clock: None,
            kept: false,
            expired: true,
            path: "private".into(),
            complete: true,
            bytes: 0,
            duration_ms: 0,
            canvas: String::new(),
        })
        .collect::<Vec<_>>();
    let mut batch = Batch::default();
    batch.start(Default::default(), &parts);
    let cancelled = batch.job.as_ref().unwrap().cancel.clone();
    let report = scan(&mut batch, &parts[..1]);
    assert!(cancelled.load(Ordering::Relaxed));
    assert_eq!(report["segments"].as_array().unwrap().len(), 1);
    let partial: Value = serde_json::from_str(&batch.report(64)).unwrap();
    assert_eq!(partial["complete"], false);
    let mut panel = super::super::Panel::default();
    panel.run(Default::default(), "private.flv".into(), None, None);
    let old = panel.cancel_scan.as_ref().unwrap().clone();
    panel.cancel();
    assert!(old.load(Ordering::Relaxed));
    assert!(panel.pending.is_none() && panel.last.is_none());
}

#[test]
fn seek_uses_the_first_irregular_packet_or_the_shorter_track() {
    let mut t = Timing::default();
    t.video.first_irregular_us = Some(90_000_000_000);
    t.video.end_us = Some(90_003_000_000);
    t.audio.end_us = Some(90_002_000_000);
    let points = navigation(&t);
    assert_eq!(review::clock(samples(points[0].1.unwrap())), "25:00:00.000");
    assert_eq!(points[1].1, None);
    assert_eq!(review::clock(samples(points[2].1.unwrap())), "25:00:01.500");
    t.audio.end_us = Some(100_000);
    assert_eq!(navigation(&t)[2].1, Some(0));
}

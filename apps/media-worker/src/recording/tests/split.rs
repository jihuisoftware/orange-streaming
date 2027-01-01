use super::*;
mod fallback;
mod planned;
mod relocate;
use orange_program::recording::split::{Phase, Request};

fn audio(ts: u32) -> Message {
    Message::Audio(ts, Bytes::from_static(&[0xaf, 1, 0]))
}

fn wait(rec: &Recorder, check: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let s = rec.status();
        if check(&s) {
            return s;
        }
        assert!(Instant::now() < end, "{s}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn edit(rev: u64, cancel: bool) -> Request {
    Request {
        run: 1,
        part: 1,
        revision: rev,
        cancel,
        keep_recent: None,
    }
}

#[test]
fn a_late_start_pause_and_new_run_have_independent_recording_clocks() {
    use orange_program::scene::capture::health::Span;
    use orange_sessions::{Journal, Launch, export, record};
    let root = tempfile::tempdir().unwrap();
    let launch = Launch {
        id: "b2".repeat(16),
        room_id: 1,
        revision: 2,
        title: "private".into(),
        actor_key: "scene".into(),
    };
    let mut journal = Journal::begin(root.path(), &launch, "scene", "", &[]).unwrap();
    let rec = Arc::new(Recorder::new(Some(journal.reporter())));
    let feed = Feed::new(rec.clone(), Some(Canvas::Portrait));
    headers(&feed);
    let picture = |ms: u32| {
        feed.native_picture(packet(true, ms), u64::from(ms) * 48, &[0; 1920])
            .unwrap();
        feed.send(audio(ms + 10)).unwrap();
    };
    picture(0);
    rec.start(spec(root.path())).unwrap();
    picture(4000);
    picture(4040);
    rec.pause(true).unwrap();
    picture(4080);
    rec.pause(false).unwrap();
    picture(8000);
    picture(8040);
    rec.stop();
    wait(&rec, |s| s["state"] == "stopped");
    rec.start(spec(root.path())).unwrap();
    picture(12000);
    picture(12040);
    assert!(rec.finish());
    journal.close("operator_stop").unwrap();
    let history = record(root.path(), 1, &launch.id).unwrap();
    let clocks = history
        .recordings
        .iter()
        .map(|file| file.programme_clock().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(clocks.len(), 3);
    for (clock, (run, part, ms)) in clocks
        .iter()
        .zip([(1, 1, 4000), (1, 2, 8000), (2, 1, 12000)])
    {
        assert_eq!(
            (clock.run, clock.part, clock.first_48k, clock.last_48k),
            (run, part, ms * 48, (ms + 40) * 48)
        );
        assert!(
            clock
                .intersection(
                    Span {
                        start_48k: 4080 * 48,
                        end_48k: 7999 * 48
                    },
                    50
                )
                .is_none()
        );
    }
    let mut bytes = vec![];
    export(root.path(), 1, &launch.id, &mut bytes).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let exported = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|row| row["type"] == "recording")
        .map(|row| row["programme_clock"].clone())
        .collect::<Vec<_>>();
    assert_eq!(json!(exported), json!(clocks));
    for file in &history.recordings {
        assert!(
            !text.contains(
                std::path::Path::new(&file.path)
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
            )
        );
    }
}

#[test]
fn manual_rollover_keeps_inter_frames_and_routes_late_aac_to_the_previous_file() {
    let dir = tempfile::tempdir().unwrap();
    let rec = Arc::new(Recorder::default());
    let feed = Feed::new(rec.clone(), Some(Canvas::Portrait));
    let other = Feed::new(rec.clone(), Some(Canvas::Landscape));
    headers(&feed);
    headers(&other);
    rec.start(spec(dir.path())).unwrap();
    assert!(rec.split(edit(0, false)).is_err());
    feed.send(packet(true, 0)).unwrap();
    feed.send(audio(21)).unwrap();
    let before = wait(&rec, |s| s["split"]["ready"] == true);
    for stale in [
        Request {
            run: 2,
            ..edit(0, false)
        },
        Request {
            part: 2,
            ..edit(0, false)
        },
        Request {
            keep_recent: Some(1),
            ..edit(0, false)
        },
        edit(1, false),
        edit(0, true),
    ] {
        assert!(rec.split(stale).is_err());
    }
    assert_eq!(rec.split(edit(0, false)), Ok(1));
    assert!(rec.split(edit(0, false)).is_err());
    other.send(packet(true, 80)).unwrap();
    feed.send(packet(false, 120)).unwrap();
    feed.send(audio(127)).unwrap();
    wait(&rec, |s| s["segment_video_ms"] == 120);
    assert_eq!(rec.status()["split"]["phase"], "waiting");
    feed.send(packet(true, 480)).unwrap();
    assert!(rec.split(edit(1, true)).is_err());
    feed.send(audio(469)).unwrap();
    wait(&rec, |s| s["split"]["phase"] == "sealing");
    feed.send(audio(490)).unwrap();
    let after = wait(&rec, |s| s["split"]["phase"] == "complete");
    assert_eq!(after["monitor_epoch"], before["monitor_epoch"]);
    assert_eq!(after["parts"], 2);
    assert!(rec.split(edit(1, false)).is_err());
    assert!(rec.finish());
    let tags_at = |s: &Value| tags(&std::fs::read(s["path"].as_str().unwrap()).unwrap());
    assert_eq!(
        tags_at(&before),
        [
            (9, 0, 0),
            (8, 0, 0),
            (9, 0, 1),
            (8, 21, 1),
            (9, 120, 1),
            (8, 127, 1),
            (8, 469, 1)
        ]
    );
    assert_eq!(
        tags_at(&after),
        [(9, 0, 0), (8, 0, 0), (9, 0, 1), (8, 10, 1)]
    );
}

#[test]
fn cancellation_pause_and_source_loss_cannot_arm_the_next_feed() {
    for mode in ["cancel", "pause", "disconnect", "stop"] {
        let dir = tempfile::tempdir().unwrap();
        let rec = Arc::new(Recorder::default());
        let feed = Feed::new(rec.clone(), Some(Canvas::Portrait));
        headers(&feed);
        rec.start(spec(dir.path())).unwrap();
        feed.send(packet(true, 0)).unwrap();
        feed.send(audio(21)).unwrap();
        wait(&rec, |s| s["split"]["ready"] == true);
        rec.split(edit(0, false)).unwrap();
        match mode {
            "cancel" => {
                assert_eq!(rec.split(edit(1, true)), Ok(2));
            }
            "pause" => {
                rec.pause(true).unwrap();
                rec.pause(false).unwrap();
            }
            "disconnect" => rec.disconnected(),
            _ => rec.stop(),
        }
        assert_eq!(rec.status()["split"]["phase"], "cancelled");
        assert!(rec.split(edit(0, false)).is_err());
        for t in [200, 400] {
            feed.send(packet(true, t)).unwrap();
            feed.send(audio(t + 20)).unwrap();
        }
        assert!(rec.finish());
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            if matches!(mode, "disconnect" | "pause") {
                2
            } else {
                1
            }
        );
    }
}

#[test]
fn a_failed_first_packet_of_the_new_file_is_never_reported_as_a_saved_split() {
    let dir = tempfile::tempdir().unwrap();
    let rec = Arc::new(Recorder::default());
    let feed = Feed::new(rec.clone(), Some(Canvas::Portrait));
    headers(&feed);
    rec.inject
        .lock()
        .unwrap()
        .fail_nth_write
        .store(3, Ordering::Relaxed);
    rec.start(spec(dir.path())).unwrap();
    feed.send(packet(true, 0)).unwrap();
    feed.send(audio(21)).unwrap();
    let original = wait(&rec, |s| s["split"]["ready"] == true);
    rec.split(edit(0, false)).unwrap();
    feed.send(packet(true, 480)).unwrap();
    let failed = wait(&rec, |s| s["state"] == "failed");
    assert_eq!(failed["split"]["phase"], "failed");
    assert_eq!(failed["parts"], 1);
    assert!(!rec.finish());
    let old = std::fs::read(original["path"].as_str().unwrap()).unwrap();
    assert_eq!(tags(&old), [(9, 0, 0), (8, 0, 0), (9, 0, 1), (8, 21, 1)]);
}

#[test]
fn rolling_retention_requires_the_operator_to_repeat_the_exact_limit() {
    let dir = tempfile::tempdir().unwrap();
    let rec = Arc::new(Recorder::default());
    let feed = Feed::new(rec.clone(), Some(Canvas::Portrait));
    headers(&feed);
    let mut settings = spec(dir.path());
    settings.keep_recent = Some(2);
    rec.start(settings).unwrap();
    feed.send(packet(true, 0)).unwrap();
    feed.send(audio(21)).unwrap();
    wait(&rec, |s| s["split"]["ready"] == true);
    assert!(rec.split(edit(0, false)).is_err());
    assert!(
        rec.split(Request {
            keep_recent: Some(3),
            ..edit(0, false)
        })
        .is_err()
    );
    assert_eq!(
        rec.split(Request {
            keep_recent: Some(2),
            ..edit(0, false)
        }),
        Ok(1)
    );
    rec.stop();
    assert!(rec.finish());
}

#[test]
fn automatic_boundary_wins_even_if_the_next_keyframe_was_queued_during_a_slow_write() {
    let mut p = Progress {
        parts: 1,
        ..Default::default()
    };
    p.split.from_part = 1;
    p.split.phase = Phase::Waiting;
    let queued = p.claim_split().unwrap();
    assert_eq!(queued, 1);
    assert!(p.claim_split().is_none());
    p.new_part(2, false);
    p.parts = 2;
    assert_eq!(p.split.phase, Phase::Superseded);
    assert_ne!(queued, p.parts);
    assert!(!p.split.busy());
}

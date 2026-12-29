use super::*;
use orange_program::recording::split::Relocate;

fn move_to(path: &std::path::Path) -> Relocate {
    Relocate {
        split: edit(0, false),
        plan: None,
        directory: path.into(),
    }
}

#[test]
fn a_refused_or_cancelled_move_keeps_the_keyframe_and_run() {
    for mode in ["cancel", "missing", "partial", "same", "auto"] {
        let root = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let rec = Arc::new(Recorder::default());
        let feed = Feed::new(rec.clone(), Some(Canvas::Portrait));
        headers(&feed);
        if mode == "partial" {
            rec.inject
                .lock()
                .unwrap()
                .fail_nth_write
                .store(3, Ordering::Relaxed);
        }
        rec.start(spec(root.path())).unwrap();
        feed.send(packet(true, 0)).unwrap();
        feed.send(audio(21)).unwrap();
        let first = wait(&rec, |s| s["split"]["ready"] == true);
        assert!(rec.relocate(move_to(root.path())).is_err());
        assert!(
            rec.relocate(move_to(std::path::Path::new("relative")))
                .is_err()
        );
        let mut stale = move_to(target.path());
        stale.split.keep_recent = Some(2);
        assert!(rec.relocate(stale).is_err());
        let mut request = move_to(target.path());
        if mode == "same" {
            request.directory = root.path().join("alias").join("..");
            std::fs::create_dir(root.path().join("alias")).unwrap();
        }
        if mode == "missing" || mode == "auto" {
            request.directory.push("deleted");
        }
        assert_eq!(rec.relocate(request.clone()), Ok(1));
        assert!(rec.relocate(request).is_err());
        if mode == "cancel" {
            rec.split(edit(1, true)).unwrap();
        }
        let at = if mode == "auto" { 2000 } else { 480 };
        feed.send(packet(true, at)).unwrap();
        feed.send(audio(at + 21)).unwrap();
        let seen = wait(&rec, |s| {
            s["split"]["ready"] == true && (s["parts"] == 2 || s["segment_video_ms"] == at)
        });
        let phase = if mode == "cancel" {
            "cancelled"
        } else {
            "refused"
        };
        assert_eq!(seen["split"]["phase"], phase);
        assert_eq!(seen["run"], first["run"]);
        assert_eq!(seen["monitor_epoch"], first["monitor_epoch"]);
        assert!(seen["fault"].is_null());
        if mode == "partial" {
            assert_eq!(seen["relocation"]["fault"], "disk_full");
        }
        assert!(rec.finish());
        assert_eq!(seen["parts"], if mode == "auto" { 2 } else { 1 });
        let original = std::path::Path::new(seen["path"].as_str().unwrap());
        assert_eq!(original.parent(), Some(root.path()));
        let packets = tags(&std::fs::read(original).unwrap());
        let expected = if mode == "auto" { 0 } else { at };
        assert!(packets.contains(&(9, expected, 1)) && packets.contains(&(8, expected + 21, 1)));
    }
}

#[test]
fn directory_change_routes_late_audio_and_survives_pause_and_resume() {
    let root = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let rec = Arc::new(Recorder::default());
    let feed = Feed::new(rec.clone(), Some(Canvas::Portrait));
    headers(&feed);
    rec.start(spec(root.path())).unwrap();
    feed.send(packet(true, 0)).unwrap();
    feed.send(audio(21)).unwrap();
    let first = wait(&rec, |s| s["split"]["ready"] == true);
    rec.relocate(move_to(target.path())).unwrap();
    feed.send(packet(true, 480)).unwrap();
    feed.send(audio(469)).unwrap();
    wait(&rec, |s| s["split"]["phase"] == "sealing");
    {
        let guard = rec.job.lock().unwrap();
        let job = guard.as_ref().unwrap();
        assert!(job.uses_directory(root.path()) && job.uses_directory(target.path()));
        assert_eq!(job.directory(), target.path());
    }
    feed.send(audio(490)).unwrap();
    let second = wait(&rec, |s| s["split"]["phase"] == "complete");
    rec.pause(true).unwrap();
    wait(&rec, |s| s["state"] == "paused");
    rec.pause(false).unwrap();
    feed.send(packet(true, 1200)).unwrap();
    feed.send(audio(1210)).unwrap();
    let third = wait(&rec, |s| s["parts"] == 3 && s["split"]["ready"] == true);
    assert!(rec.finish());
    assert_eq!(first["run"], third["run"]);
    let read = |s: &Value| tags(&std::fs::read(s["path"].as_str().unwrap()).unwrap());
    assert_eq!(read(&first).last(), Some(&(8, 469, 1)));
    for v in [&second, &third] {
        let p = std::path::Path::new(v["path"].as_str().unwrap());
        assert_eq!(p.parent(), Some(target.path()));
        assert_eq!(read(v), [(9, 0, 0), (8, 0, 0), (9, 0, 1), (8, 10, 1)]);
    }
}

#[cfg(windows)]
#[test]
fn rolling_expiry_across_directories_needs_the_existing_limit() {
    let root = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let rec = Arc::new(Recorder::default());
    let feed = Feed::new(rec.clone(), Some(Canvas::Portrait));
    headers(&feed);
    let mut settings = spec(root.path());
    settings.keep_recent = Some(1);
    rec.start(settings).unwrap();
    feed.send(packet(true, 0)).unwrap();
    feed.send(audio(21)).unwrap();
    let first = wait(&rec, |s| s["split"]["ready"] == true);
    let mut req = move_to(target.path());
    assert!(rec.relocate(req.clone()).is_err());
    req.split.keep_recent = Some(1);
    rec.relocate(req).unwrap();
    feed.send(packet(true, 480)).unwrap();
    feed.send(audio(490)).unwrap();
    let second = wait(&rec, |s| s["split"]["phase"] == "complete");
    assert!(rec.finish());
    assert!(!std::path::Path::new(first["path"].as_str().unwrap()).exists());
    assert!(std::path::Path::new(second["path"].as_str().unwrap()).exists());
}

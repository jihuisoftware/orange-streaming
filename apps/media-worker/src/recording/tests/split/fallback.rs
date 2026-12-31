use super::*;
use orange_program::recording::split::{Plan, Relocate, Trigger};
use std::path::Path;

fn backup(path: &Path) -> Relocate {
    Relocate {
        split: edit(0, false),
        directory: path.into(),
        plan: Some(Plan {
            trigger: Trigger::StorageFault,
            canonical: path.canonicalize().unwrap(),
        }),
    }
}

fn ready(dir: &Path, keep: Option<u16>) -> (Arc<Recorder>, Feed) {
    let rec = Arc::new(Recorder::default());
    let feed = Feed::new(rec.clone(), Some(Canvas::Portrait));
    headers(&feed);
    let mut settings = spec(dir);
    settings.keep_recent = keep;
    rec.start(settings).unwrap();
    feed.send(packet(true, 0)).unwrap();
    feed.send(audio(21)).unwrap();
    wait(&rec, |s| s["split"]["ready"] == true);
    (rec, feed)
}

fn fail_next(rec: &Recorder) {
    rec.job
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .shared
        .injection
        .fail_nth_write
        .store(1, Ordering::Relaxed);
}

fn trigger(rec: &Recorder, feed: &Feed) {
    fail_next(rec);
    feed.send(packet(false, 320)).unwrap();
    let s = wait(rec, |s| s["relocation"]["recovery"]["cause"] == "disk_full");
    assert_eq!(s["state"], "waiting_keyframe");
    assert_eq!(s["relocation"]["plan"]["due"], true);
    assert!(s["monitor_epoch"].is_null());
}

#[test]
fn storage_fault_waits_for_new_headers_isolates_old_audio_and_consumes_one_plan() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let (r, feed) = ready(a.path(), None);
    let original = r.status();
    let plan = backup(b.path());
    assert_eq!(r.relocate(plan.clone()), Ok(1));
    assert!(r.relocate(plan).is_err());
    assert_eq!(r.status()["relocation"]["plan"]["due"], false);
    assert!(!feed.take_backup_keyframe());
    trigger(&r, &feed);
    let other = Feed::new(r.clone(), Some(Canvas::Landscape));
    let external = Feed::new(r.clone(), None);
    let mut publish_only = feed.clone();
    publish_only.publish_only();
    assert!(!other.take_backup_keyframe());
    assert!(!external.take_backup_keyframe());
    assert!(!publish_only.take_backup_keyframe());
    assert!(feed.take_backup_keyframe());
    assert!(!feed.take_backup_keyframe());
    feed.send(packet(false, 400)).unwrap();
    feed.send(audio(420)).unwrap();
    r.send(
        Some(Canvas::Portrait),
        &Headers::default(),
        &packet(true, 440),
    );
    assert_eq!(std::fs::read_dir(b.path()).unwrap().count(), 0);
    feed.send(packet(true, 800)).unwrap();
    feed.send(audio(790)).unwrap();
    let opened = wait(&r, |s| s["parts"] == 2);
    assert_eq!(opened["state"], "waiting_keyframe");
    assert!(opened["relocation"]["recovery"]["resumed_part"].is_null());
    feed.send(audio(810)).unwrap();
    let done = wait(&r, |s| s["state"] == "recording");
    assert_eq!(done["split"]["phase"], "complete");
    assert_eq!(done["relocation"]["recovery"]["resumed_part"], 2);
    let report: orange_program::recording::split::RecoveryReport =
        serde_json::from_value(done["relocation"]["recovery"].clone()).unwrap();
    assert!(report.valid() && report.requested_idr);
    assert_eq!(report.discarded_video, 2);
    assert_eq!(report.video_interval_ms, Some(800));
    assert!(!feed.take_backup_keyframe());
    assert_eq!(done["run"], original["run"]);
    assert_ne!(done["monitor_epoch"], original["monitor_epoch"]);
    let file = Path::new(done["path"].as_str().unwrap());
    assert_eq!(file.parent().unwrap(), b.path().canonicalize().unwrap());
    fail_next(&r);
    feed.send(packet(false, 840)).unwrap();
    let failed = wait(&r, |s| s["state"] == "failed");
    assert_eq!(failed["fault"], "disk_full");
    assert_eq!(
        failed["relocation"]["recovery"],
        done["relocation"]["recovery"]
    );
    assert!(!r.finish());
    assert_eq!(std::fs::read_dir(b.path()).unwrap().count(), 1);
    assert_eq!(
        tags(&std::fs::read(file).unwrap()),
        [(9, 0, 0), (8, 0, 0), (9, 0, 1), (8, 10, 1)]
    );
    assert_eq!(
        tags(&std::fs::read(original["path"].as_str().unwrap()).unwrap()).last(),
        Some(&(8, 21, 1))
    );
}

#[test]
fn storage_fault_rejects_stale_paths_and_stops_if_no_fresh_media_arrives() {
    for case in [
        "alias",
        "changed",
        "stopped",
        "disconnect",
        "paused",
        "missing_audio",
        "cancel",
    ] {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let (r, feed) = ready(a.path(), None);
        let mut request = backup(b.path());
        if case == "alias" {
            assert_eq!(a.path().parent(), b.path().parent());
            request.directory = b.path().join("..").join(a.path().file_name().unwrap());
            request.plan.as_mut().unwrap().canonical = a.path().canonicalize().unwrap();
        }
        if case == "changed" {
            request.plan.as_mut().unwrap().canonical = a.path().canonicalize().unwrap();
        }
        r.relocate(request).unwrap();
        if case == "cancel" {
            r.split(edit(1, true)).unwrap();
            fail_next(&r);
            feed.send(packet(false, 320)).unwrap();
            assert_eq!(wait(&r, |s| s["state"] == "failed")["fault"], "disk_full");
        } else {
            trigger(&r, &feed);
            match case {
                "stopped" => r.stop_if(Some(1)).unwrap(),
                "disconnect" => r.disconnected(),
                "paused" => r.pause(true).unwrap(),
                _ => {
                    feed.send(packet(true, 600)).unwrap();
                    if case == "missing_audio" {
                        wait(&r, |s| s["parts"] == 2);
                        r.stop_if(Some(1)).unwrap();
                    }
                }
            }
            let failed = wait(&r, |s| s["state"] == "failed");
            let report: orange_program::recording::split::RecoveryReport =
                serde_json::from_value(failed["relocation"]["recovery"].clone()).unwrap();
            assert!(report.valid() && report.resumed_part.is_none());
            assert_eq!(serde_json::json!(report.failure), failed["fault"]);
            assert_eq!(
                failed["fault"],
                if matches!(case, "alias" | "changed") {
                    "directory"
                } else {
                    "disk_full"
                },
                "{case}"
            );
        }
        assert!(!r.finish());
        assert_eq!(
            std::fs::read_dir(b.path()).unwrap().count(),
            usize::from(case == "missing_audio")
        );
        assert_eq!(std::fs::read_dir(a.path()).unwrap().count(), 1);
    }
}

#[test]
fn storage_fault_cannot_recover_an_encoder_or_admission_failure() {
    for reason in [
        Fault::QueueBytes,
        Fault::QueuePackets,
        Fault::Audio,
        Fault::Video,
        Fault::Writer,
        Fault::Container,
    ] {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let (r, _feed) = ready(a.path(), None);
        r.relocate(backup(b.path())).unwrap();
        let job = r.job.lock().unwrap();
        job.as_ref().unwrap().shared.fail(reason.into());
        drop(job);
        assert!(!r.finish());
        assert_eq!(std::fs::read_dir(b.path()).unwrap().count(), 0);
    }
}

#[cfg(windows)]
#[test]
fn storage_fault_preserves_the_old_volume_and_restarts_retention_on_the_new_one() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let (r, feed) = ready(a.path(), Some(1));
    let mut plan = backup(b.path());
    plan.split.keep_recent = Some(1);
    r.relocate(plan).unwrap();
    feed.send(packet(true, 2000)).unwrap();
    feed.send(audio(2010)).unwrap();
    wait(&r, |s| s["parts"] == 2 && s["split"]["from_part"] == 2);
    fail_next(&r);
    feed.send(packet(false, 2100)).unwrap();
    wait(&r, |s| s["relocation"]["recovery"]["cause"] == "disk_full");
    for t in [3000, 5000, 7000] {
        feed.send(packet(true, t)).unwrap();
        feed.send(audio(t + 10)).unwrap();
    }
    let done = wait(&r, |s| s["parts"] == 5 && s["state"] == "recording");
    assert_eq!(done["relocation"]["recovery"]["resumed_part"], 3);
    assert!(r.finish());
    assert_eq!(std::fs::read_dir(a.path()).unwrap().count(), 2);
    assert_eq!(std::fs::read_dir(b.path()).unwrap().count(), 1);
}

#[test]
fn storage_fault_cannot_confirm_video_only_files_by_rolling_into_another_part() {
    let original = tempfile::tempdir().unwrap();
    let spare = tempfile::tempdir().unwrap();
    let (rec, feed) = ready(original.path(), None);
    rec.relocate(backup(spare.path())).unwrap();
    trigger(&rec, &feed);
    feed.send(packet(true, 600)).unwrap();
    wait(&rec, |s| s["parts"] == 2);
    // This audio precedes the first backup key and cannot qualify the part.
    feed.send(audio(590)).unwrap();
    feed.send(packet(true, 2600)).unwrap();
    feed.send(audio(2610)).unwrap();
    let end = wait(&rec, |s| {
        s["state"] == "failed" || s["state"] == "recording"
    });
    assert_eq!(end["state"], "failed");
    assert!(end["relocation"]["recovery"]["resumed_part"].is_null());
    assert_eq!(end["parts"], 2);
    assert!(!rec.finish());
    assert_eq!(std::fs::read_dir(spare.path()).unwrap().count(), 1);
}

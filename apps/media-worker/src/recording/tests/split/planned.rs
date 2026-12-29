//! Planned relocation tests keep all filesystem pressure synthetic.
use super::*;
use orange_program::recording::split::{Plan, Relocate, Trigger};
use std::path::Path;

fn planned(path: &Path, trigger: Trigger) -> Relocate {
    Relocate {
        split: edit(0, false),
        directory: path.into(),
        plan: Some(Plan {
            canonical: path.canonicalize().unwrap(),
            trigger,
        }),
    }
}

fn arm(dir: &Path, low: bool) -> (Arc<Recorder>, Feed) {
    let rec = Arc::new(Recorder::default());
    let feed = Feed::new(rec.clone(), Some(Canvas::Portrait));
    headers(&feed);
    rec.inject.lock().unwrap().low = low;
    let mut settings = spec(dir);
    if low {
        settings.segment_seconds = 60;
    }
    rec.start(settings).unwrap();
    feed.send(packet(true, 0)).unwrap();
    feed.send(audio(21)).unwrap();
    wait(&rec, |s| s["split"]["ready"] == true);
    (rec, feed)
}

#[test]
fn reserve_warning_moves_before_a_fault_and_drains_trailing_aac() {
    let root = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let (rec, feed) = arm(root.path(), true);
    let first = rec.status();
    let request = planned(target.path(), Trigger::LowSpace { headroom_mib: 64 });
    assert_eq!(rec.relocate(request.clone()), Ok(1));
    assert!(rec.relocate(request).is_err());
    assert_eq!(
        rec.status()["relocation"]["plan"]["threshold_bytes"],
        96 * MIB
    );
    feed.send(packet(true, 1100)).unwrap();
    feed.send(audio(1110)).unwrap();
    feed.send(packet(false, 2500)).unwrap();
    feed.send(packet(false, 3700)).unwrap();
    let low = wait(&rec, |s| s["relocation"]["plan"]["due"] == true);
    assert_eq!(low["free_bytes"], 48 * MIB);
    assert_eq!(low["parts"], 1);
    feed.send(packet(true, 3800)).unwrap();
    feed.send(audio(3790)).unwrap();
    feed.send(audio(3810)).unwrap();
    let done = wait(&rec, |s| s["split"]["phase"] == "complete");
    assert_eq!(done["parts"], 2);
    assert_eq!(done["run"], first["run"]);
    assert_eq!(done["monitor_epoch"], first["monitor_epoch"]);
    assert!(done["relocation"]["plan"].is_null());
    assert_eq!(
        Path::new(done["path"].as_str().unwrap()).parent(),
        Some(target.path())
    );
    assert!(rec.finish());
    let read = |s: &Value| tags(&std::fs::read(s["path"].as_str().unwrap()).unwrap());
    assert_eq!(read(&first).last(), Some(&(8, 3790, 1)));
    assert_eq!(read(&done).last(), Some(&(8, 10, 1)));
}

#[test]
fn elapsed_plan_survives_rotation_and_cannot_follow_another_folder() {
    for stale in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let (rec, feed) = arm(root.path(), false);
        let mut request = planned(target.path(), Trigger::After { seconds: 3 });
        if stale {
            request.plan.as_mut().unwrap().canonical = root.path().canonicalize().unwrap();
        }
        rec.relocate(request).unwrap();
        feed.send(packet(false, 1800)).unwrap();
        feed.send(packet(true, 2000)).unwrap();
        feed.send(audio(2010)).unwrap();
        let rotated = wait(&rec, |s| {
            s["parts"] == 2 && s["duration_ms"].as_u64().unwrap_or(0) >= 1810
        });
        assert_eq!(rotated["split"]["phase"], "waiting");
        assert_eq!(rotated["split"]["from_part"], 2);
        assert!(!rotated["relocation"]["plan"]["due"].as_bool().unwrap());
        assert!(rec.split(edit(1, true)).is_err());
        feed.send(packet(false, 3330)).unwrap();
        wait(&rec, |s| s["relocation"]["plan"]["due"] == true);
        feed.send(packet(true, 3600)).unwrap();
        feed.send(audio(3610)).unwrap();
        let done = wait(&rec, |s| {
            s["split"]["phase"] == if stale { "refused" } else { "complete" }
        });
        assert!(rec.finish());
        if stale {
            assert_eq!(done["parts"], 2);
            assert_eq!(done["relocation"]["fault"], "directory");
            assert_eq!(std::fs::read_dir(target.path()).unwrap().count(), 0);
            assert!(
                tags(&std::fs::read(done["path"].as_str().unwrap()).unwrap())
                    .contains(&(9, 1600, 1))
            );
        } else {
            assert_eq!(done["parts"], 3);
            assert_eq!(
                Path::new(done["path"].as_str().unwrap()).parent(),
                Some(target.path())
            );
        }
    }
}

#[test]
fn invalid_or_interrupted_plans_never_create_a_file() {
    for end in ["cancel", "pause", "loss", "stop"] {
        let root = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let (rec, _feed) = arm(root.path(), false);
        for bad in [
            Trigger::After { seconds: 0 },
            Trigger::After { seconds: 86401 },
            Trigger::LowSpace { headroom_mib: 63 },
            Trigger::LowSpace {
                headroom_mib: 65537,
            },
        ] {
            assert!(rec.relocate(planned(target.path(), bad)).is_err());
        }
        rec.relocate(planned(target.path(), Trigger::After { seconds: 10 }))
            .unwrap();
        match end {
            "cancel" => {
                rec.split(edit(1, true)).unwrap();
            }
            "pause" => rec.pause(true).unwrap(),
            "loss" => rec.disconnected(),
            _ => rec.stop(),
        }
        assert_eq!(rec.status()["split"]["phase"], "cancelled");
        assert!(rec.finish());
        assert_eq!(std::fs::read_dir(target.path()).unwrap().count(), 0);
    }
}

#[test]
fn only_the_keyframe_admitted_for_this_plan_follows_a_queued_rotation() {
    use crate::recording::split::Armed;
    let folder = tempfile::tempdir().unwrap();
    let plan = planned(folder.path(), Trigger::LowSpace { headroom_mib: 64 })
        .plan
        .unwrap();
    assert!(Armed::new(plan.clone(), 0, 32, None).is_err());
    let mut p = Progress {
        parts: 2,
        has_audio: true,
        move_plan: Some(Armed::new(plan, 0, 32, Some(200 * MIB)).unwrap()),
        ..Default::default()
    };
    p.split.phase = Phase::Waiting;
    p.split.from_part = 2;
    assert_eq!(p.claim_split(), None);
    p.free_bytes = Some(96 * MIB + 1);
    assert_eq!(p.claim_split(), None);
    p.free_bytes = Some(96 * MIB);
    assert_eq!(p.claim_split(), Some(2));
    p.new_part(3, false);
    p.parts = 3;
    assert_eq!(p.split.phase, Phase::Queued);
    assert!(!p.follows_rollover(1));
    assert!(p.follows_rollover(2));
    assert_eq!(p.claim_split(), None);
    p.new_part(4, true);
    assert_eq!(p.split.from_part, 3);
    assert_eq!(p.split.phase, Phase::Sealing);
    assert!(!p.follows_rollover(2));
}

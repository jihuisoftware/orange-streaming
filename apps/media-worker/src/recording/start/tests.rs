use super::*;
use serde_json::json;

fn plan(path: &Path, expected: u64, after_run: u64, seconds: u32) -> Edit {
    let recording: Recording =
        serde_json::from_value(json!({"directory":path,"segment_seconds":30,
        "canvas":"landscape","container":"mp4"}))
        .unwrap();
    Edit::Arm {
        expected,
        after_run,
        seconds,
        recording,
        canonical: path.canonicalize().unwrap(),
    }
}

#[tokio::test]
async fn scheduled_recording_wakeup_rechecks_replacement_and_run() {
    let dir = tempfile::tempdir().unwrap();
    let recorder = Recorder::default();
    let arm = |rev, run, seconds| recorder.edit_start(plan(dir.path(), rev, run, seconds));
    assert!(arm(0, 0, 0).is_err() && arm(0, 0, MAX_SECONDS + 1).is_err());
    assert!(arm(0, 1, 1).is_err());
    assert_eq!(arm(0, 0, 30), Ok(1));
    assert!(recorder.status().is_null() && !recorder.armed());
    let report = serde_json::to_string(&recorder.start_status()).unwrap();
    assert!(!report.contains("directory") && !report.contains("canonical"));
    assert!(!report.contains(dir.path().file_name().unwrap().to_str().unwrap()));
    assert!(arm(1, 0, 1).is_err());
    let Edit::Arm { recording, .. } = plan(dir.path(), 0, 0, 30) else {
        unreachable!()
    };
    assert!(recorder.start_if(recording, Some(0)).is_err());
    assert!(recorder.stop_if(Some(0)).is_err());
    let change = async {
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(recorder.edit_start(Edit::Cancel { expected: 1 }), Ok(2));
        assert_eq!(arm(2, 0, 1), Ok(3));
        assert!(recorder.edit_start(Edit::Cancel { expected: 1 }).is_err());
        recorder.start_due();
        assert!(recorder.status().is_null());
    };
    let now = Instant::now();
    let (_, done) = tokio::join!(
        change,
        tokio::time::timeout(Duration::from_secs(5), recorder.wait_for_start())
    );
    done.unwrap();
    assert!(now.elapsed() >= Duration::from_secs(1));
    assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
    recorder.start_due();
    recorder.start_due();
    assert_eq!(recorder.status()["run"], 1);
    assert!(recorder.start_status().remaining_ms.is_none());
    assert!(arm(3, 1, 30).is_err());
    assert!(recorder.edit_start(Edit::Cancel { expected: 3 }).is_err());
    recorder.stop_if(Some(1)).unwrap();
    for _ in 0..200 {
        if recorder.status()["state"] == "stopped" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(arm(3, 0, 1).is_err());
    assert_eq!(arm(3, 1, 1), Ok(4));
    assert!(recorder.finish());
    assert!(recorder.start_status().remaining_ms.is_none());
    assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
}

#[test]
fn recording_window_missed_start_cannot_be_replayed_by_a_timer_wakeup() {
    use orange_program::{end_timer::start::Window, scene::automation::Trigger};
    let dir = tempfile::tempdir().unwrap();
    let recorder = Recorder::default();
    let Edit::Arm {
        recording,
        canonical,
        ..
    } = plan(dir.path(), 0, 0, 5)
    else {
        unreachable!()
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let at = |offset| Trigger::AtTime {
        unix_seconds: now + offset,
        offset_minutes: 0,
    };
    let window = Window {
        start: at(10),
        end: at(60),
    };
    let command = Edit::Window {
        expected: 0,
        after_run: 0,
        window,
        recording,
        canonical,
    };
    recorder.edit_start(command.clone()).unwrap();
    {
        let mut state = recorder.scheduled_start.lock().unwrap();
        let When::Window(c) = &mut state.plan.as_mut().unwrap().when else {
            unreachable!()
        };
        c.expire_start();
    }
    recorder.start_due();
    recorder.start_due();
    let (start, windows) = recorder.start_snapshot();
    assert_eq!(windows.skipped, Some(Skip::Missed));
    assert!(start.remaining_ms.is_none() && windows.pending.is_none());
    assert!(recorder.edit_start(command).is_err());
    assert!(recorder.status().is_null() && std::fs::read_dir(dir.path()).unwrap().next().is_none());
}

#[test]
fn scheduled_recording_mismatched_directory_fails_closed_on_writer() {
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let recorder = Recorder::default();
    let mut request = plan(dir.path(), 0, 0, 5);
    if let Edit::Arm { canonical, .. } = &mut request {
        *canonical = other.path().canonicalize().unwrap();
    }
    recorder.edit_start(request).unwrap();
    recorder
        .scheduled_start
        .lock()
        .unwrap()
        .plan
        .as_mut()
        .unwrap()
        .when = When::After(Instant::now());
    recorder.start_due();
    for _ in 0..200 {
        if recorder.status()["state"] == "failed" {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(recorder.status()["fault"], "directory");
    assert!(!recorder.finish());
    for folder in [&dir, &other] {
        assert!(std::fs::read_dir(folder.path()).unwrap().next().is_none());
    }
}

//! A real, isolated Windows duration patch error. Both RTMP listeners
//! keep receiving the programme while the worker switches recording files.
use super::*;

#[test]
#[ignore = "packaged worker, disposable MP4 files and two local RTMP listeners"]
fn storage_fault_moves_one_run_to_a_preapproved_folder() {
    let exe = PathBuf::from(std::env::var_os("ORANGE_TEST_PROGRAM_WORKER").unwrap());
    let home = tempfile::tempdir().unwrap();
    let wide = tempfile::tempdir().unwrap();
    let tall = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    let backup = home.path().join("private-storage-spare");
    fs::create_dir(&backup).unwrap();
    let approved = backup.canonicalize().unwrap();
    let (mut a, wide_addr, wide_url) = receive(&exe, wide.path());
    let (mut b, tall_addr, tall_url) = receive(&exe, tall.path());
    let (mut sender, control) = start_executable(
        &exe,
        home.path(),
        json!([{"id":"wide","server":wide_url,"stream_key":"unused","canvas":"landscape"},
          {"id":"tall","server":tall_url,"stream_key":"unused","canvas":"portrait"}]),
        json!({"session":session(),"test_pattern":{"tone":true},
            "recording":{"directory":source.path(),"canvas":"landscape","reserve_mib":32,
            "segment_seconds":4,"container":"mp4"}}),
    );
    let start = wait(&control, |s| {
        let r = &s["recording"];
        r["parts"] == 1
            && r["split"]["ready"] == true
            && r["segment_video_ms"].as_u64().unwrap_or(0) > 1200
            && s["destinations"]
                .as_array()
                .is_some_and(|list| list.len() == 2 && list.iter().all(|d| d["state"] == "sending"))
    });
    let before = links(&start);
    assert_eq!(start["recording"]["relocation"]["storage_fault"], true);
    command(
        &control,
        json!({"command":"set_recording_timer","edit":{"run":1,"timer":{"expected":0,"change":{"operation":"arm","seconds":60}}}}),
    );
    let plan = json!({"command":"relocate_recording","session_id":ID,"edit":{
        "directory":backup,"split":{"run":1,"part":1,"revision":0,"cancel":false,"keep_recent":null},
        "plan":{"trigger":{"kind":"storage_fault"},"canonical":approved}}});
    assert_eq!(command(&control, plan.clone())["split_revision"], 1);
    assert!(admin(&control, plan.clone()).get("error").is_some());
    let second = wait(&control, |s| {
        let r = &s["recording"];
        r["parts"] == 2 && r["segment_video_ms"].as_u64().unwrap_or(0) > 650
    });
    assert_eq!(second["recording"]["split"]["phase"], "waiting");
    assert_eq!(second["recording"]["split"]["from_part"], 2);
    assert!(fs::read_dir(&backup).unwrap().next().is_none());
    let lock = recording_lock::lock_patch(source.path(), &second, 2);
    let resumed = wait(&control, |s| {
        let r = &s["recording"];
        assert_ne!(r["state"], "failed", "{r}");
        r["relocation"]["recovery"]["resumed_part"] == 4
            && r["segment_video_ms"].as_u64().unwrap_or(0) > 2350
    });
    drop(lock);
    let r = &resumed["recording"];
    assert_eq!(r["run"], 1);
    assert_eq!(r["relocation"]["recovery"]["cause"], "sync");
    assert_eq!(r["relocation"]["recovery"]["from_part"], 3);
    let report: orange_program::recording::split::RecoveryReport =
        serde_json::from_value(r["relocation"]["recovery"].clone()).unwrap();
    assert!(report.valid() && report.requested_idr);
    assert!(report.video_interval_ms.is_some_and(|ms| ms >= 40));
    assert_eq!(r["split"]["phase"], "complete");
    assert!(r["relocation"]["plan"].is_null());
    assert_ne!(r["monitor_epoch"], start["recording"]["monitor_epoch"]);
    assert_eq!(r["stop_timer"]["revision"], 1);
    assert!(
        r["stop_timer"]["remaining_ms"].as_u64().unwrap()
            < second["recording"]["stop_timer"]["remaining_ms"]
                .as_u64()
                .unwrap()
    );
    assert_eq!(
        Path::new(r["path"].as_str().unwrap()).parent().unwrap(),
        approved
    );
    assert!(admin(&control, plan).get("error").is_some());
    assert_eq!(links(&resumed), before);
    command(&control, json!({"command":"shutdown"}));
    wait_exit(&mut sender);
    for (child, addr) in [(&mut a, &wide_addr), (&mut b, &tall_addr)] {
        let received = wait(addr, |s| s["source"] == "idle");
        assert_eq!(received["ingest"]["connections"], 1);
        command(addr, json!({"command":"shutdown"}));
        wait_exit(child);
    }
    let root = home.path().join(crate::WORKER_PROFILE);
    let log = orange_sessions::record(&root, 1, ID).unwrap();
    assert_eq!(log.lost, 0);
    assert_eq!(log.recording_runs.len(), 1);
    assert!(log.recording_runs[0].closed && log.recording_runs[0].fault.is_none());
    assert_eq!(log.recordings.len(), 4);
    let mut sealed = 0;
    let mut new_frames = 0;
    for part in &log.recordings {
        let path = Path::new(&part.path);
        if part.complete {
            let info = recovery::inspect(path).unwrap();
            assert!(info.indexed && info.audio_packets > 0 && info.discarded() == 0);
            eprintln!(
                "Backup media check part {} frames {}, on backup {}, canonical {}",
                sealed + 1,
                info.frames,
                path.parent().unwrap() == approved,
                path == path.canonicalize().unwrap()
            );
            assert_eq!(decoded_frames(path), info.frames);
            sealed += 1;
            if path.parent().unwrap() == approved {
                new_frames = info.frames;
            }
        } else {
            assert_eq!(part.path, second["recording"]["path"].as_str().unwrap());
            let original = fs::read(path).unwrap();
            let copy = recovery::save_copy(path, source.path()).unwrap();
            assert_eq!(fs::read(path).unwrap(), original);
            eprintln!("Checking recovered copy");
            assert!(decoded_frames(&copy.path) > 75);
        }
    }
    assert_eq!(sealed, 3);
    assert!(new_frames > 50);
    assert_eq!(log.outputs.len(), 2);
    assert!(
        log.outputs
            .iter()
            .all(|d| d.retries == 0 && d.connections.total == 1)
    );
    for label in [
        "recording_backup_armed",
        "recording_backup_sync",
        "recording_backup_resumed",
    ] {
        assert_eq!(
            log.events
                .iter()
                .filter(|e| e.2 == "recording" && e.3 == label)
                .count(),
            1
        );
    }
    let mut report = Vec::new();
    orange_sessions::export(&root, 1, ID, &mut report).unwrap();
    let text = String::from_utf8(report).unwrap();
    assert!(!text.contains("private-storage-spare"));
    let reports = text
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .filter_map(|row| row.get("recording_recovery").cloned())
        .collect::<Vec<_>>();
    assert_eq!(reports, [r["relocation"]["recovery"].clone()]);
    assert_eq!(
        log.events
            .iter()
            .filter(|e| e.2 == "recording_recovery")
            .count(),
        1
    );
    println!(
        "Storage backup evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),
        "os":std::env::consts::OS,"arch":std::env::consts::ARCH,"run":1,"parts":4,"sealed":sealed,"backup_frames":new_frames,"recovered_copy":true,
        "trigger":"sync","timing":reports[0],"timer_kept":true,"retries":0,"redacted":true,"wide":movie(wide.path()),"tall":movie(tall.path())})
    );
}

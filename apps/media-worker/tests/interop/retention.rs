//! Protect one open file and one finalized file. Other files still expire
//! by their original handles and the sender must not reconnect.
use super::*;

fn keep(run: u64, part: u32) -> Value {
    json!({"command":"keep_recording_part","session_id":ID,"edit":{"run":run,"part":part,"limit":1}})
}

fn settled(addr: &str, run: u64, part: u32) -> Value {
    wait(addr, |s| {
        let r = &s["recording"];
        assert_ne!(r["state"], "failed", "{r}");
        r["state"] == "recording"
            && r["run"] == run
            && r["parts"] == part
            && r["segment_video_ms"].as_u64().is_some_and(|n| n >= 520)
            && s["destinations"][0]["state"] == "sending"
    })
}

#[test]
#[ignore = "packaged Windows worker, disposable directories and FFmpeg loopback"]
fn keep_open_and_closed_files_across_expiry_and_a_new_run() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let endpoint = format!("rtmp://{addr}/live");
    let mut sink = receiver(&format!("{endpoint}/demo"), root, "network");
    let mut recording = spec(root, "landscape", 2);
    recording["keep_recent"] = 1.into();
    let other = root.join("Orange-000-00-0001-00.mp4");
    std::fs::write(&other, b"unrelated file").unwrap();
    let (mut worker, addr) = start_executable(
        &exe(),
        root,
        json!([{"id":"wide","stream_key":"demo","server":endpoint,"canvas":"landscape"}]),
        json!({"session":session(),"test_pattern":{"tone":true},"recording":recording}),
    );
    let first = settled(&addr, 1, 1);
    let conn = &first["destinations"][0]["connection"];
    let mark = super::super::bookmarks::mark(&addr, 0, 1, 1, "highlight");
    let mut wrong = keep(1, 1);
    wrong["session_id"] = "stale".into();
    assert_eq!(admin(&addr, wrong)["error"], "stale session");
    let mut changed = keep(1, 1);
    changed["edit"]["limit"] = 2.into();
    assert!(admin(&addr, changed)["error"].is_string());
    assert!(admin(&addr, keep(1, 2))["error"].is_string());
    assert_eq!(command(&addr, keep(1, 1))["kept_part"], 1);
    assert!(admin(&addr, keep(1, 1))["error"].is_string());

    let third = settled(&addr, 1, 3);
    let status = &third["recording"]["protection"];
    assert_eq!(status["count"], 1);
    assert_eq!(status["unconfirmed"], 0);
    assert_eq!(status["candidates"].as_array().unwrap().len(), 2);
    assert_eq!(status["candidates"][1]["part"], 2);
    assert_eq!(status["candidates"][1]["closed"], true);
    assert!(!status.to_string().contains("Orange-"));
    assert_eq!(command(&addr, keep(1, 2))["kept_part"], 2);
    let fifth = settled(&addr, 1, 5);
    let active = &fifth["recording"];
    assert_eq!(active["expired"], 1);
    assert_eq!(active["protection"]["count"], 2);
    assert_eq!(active["protection"]["pending"], 0);
    assert_eq!(active["protection"]["unconfirmed"], 0);
    assert!(admin(&addr, keep(1, 3))["error"].is_string());
    assert_eq!(fifth["destinations"][0]["connection"], *conn);
    command(&addr, json!({"command":"stop_recording","expected_run":1}));
    let stopped = wait(&addr, |s| s["recording"]["state"] == "stopped");
    assert_eq!(stopped["recording"]["expired"], 2);
    assert!(admin(&addr, keep(1, 5))["error"].is_string());
    let old = PathBuf::from(first["recording"]["path"].as_str().unwrap());
    let original = std::fs::read(&old).unwrap();

    recording["container"] = "flv".into();
    command(
        &addr,
        json!({"command":"start_recording","expected_run":1,"recording":recording}),
    );
    let next = settled(&addr, 2, 1);
    assert_eq!(next["recording"]["protection"]["count"], 0);
    assert!(admin(&addr, keep(1, 1))["error"].is_string());
    assert_eq!(command(&addr, keep(2, 1))["kept_part"], 1);
    let last = settled(&addr, 2, 3);
    assert_eq!(last["destinations"][0]["connection"], *conn);
    assert_eq!(last["recording"]["protection"]["unconfirmed"], 0);
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    wait_exit(&mut sink);
    assert_eq!(std::fs::read(&other).unwrap(), b"unrelated file");
    assert_eq!(std::fs::read(&old).unwrap(), original);

    let db = root.join(crate::WORKER_PROFILE);
    let log = orange_sessions::record(&db, 1, ID).unwrap();
    assert_eq!(log.lost, 0);
    assert_eq!(log.recording_marks[0].at_ms, mark);
    assert_eq!(log.recording_marks[0].path, log.recordings[0].path);
    assert_eq!(log.recordings.len(), 8);
    assert_eq!(
        log.events
            .iter()
            .filter(|v| v.2 == "recording" && v.3 == "recording_kept")
            .count(),
        3
    );
    let mut frames = vec![];
    for (i, file) in log.recordings.iter().enumerate() {
        let path = Path::new(&file.path);
        assert_eq!(file.kept, matches!(i, 0 | 1 | 5));
        assert_eq!(file.expired, matches!(i, 2 | 3 | 6));
        assert_ne!(path.exists(), file.expired);
        if !file.expired {
            assert!(file.complete);
            let data = check_file(path, "1280,720", 25);
            frames.push(data["frames"].as_u64().unwrap());
        }
    }
    let mut raw = vec![];
    orange_sessions::export(&db, 1, ID, &mut raw).unwrap();
    let export = String::from_utf8(raw).unwrap();
    assert!(!export.contains("Orange-") && !export.contains("127.0.0.1"));
    assert_eq!(export.matches("\"kept\":true").count(), 3);
    let network = check_file(&root.join("network.flv"), "1280,720", 25);
    eprintln!(
        "Rolling retention evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"runs":2,"limit":1,"parts":8,
        "kept":[1,2,6],"expired":[3,4,7],"decoded_frames":frames,"network_frames":network["frames"],
        "closed_part":true,"open_part":true,"stale_denied":true,"same_connection":true,
        "bookmark":true,"kept_file_unchanged":true,"unrelated_unchanged":true,"redacted":true})
    );
}

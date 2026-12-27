//! Live controller to journal to local highlight. Use only a fresh profile.
use super::*;
use orange_program::recording::recovery;

const NOTE: &str = "private annotation 4821";
fn edit(version: u32, run: u64, part: u32, tag: &str) -> Value {
    json!({"command":"mark_recording","session_id":ID,
        "mark":{"version":version,"seen_ms":0,"run":run,"part":part,"category":tag,"note":NOTE}})
}
fn ready(addr: &str, run: u64, part: u32, ms: u64) -> Value {
    wait(addr, |s| {
        let r = &s["recording"];
        assert_ne!(r["state"], "failed", "recording failed");
        r["state"] == "recording"
            && r["run"] == run
            && r["parts"] == part
            && r["segment_video_ms"].as_u64().unwrap_or(0) >= ms
    })
}
pub(super) fn mark(addr: &str, version: u32, run: u64, part: u32, category: &str) -> u64 {
    let mut request = edit(version, run, part, category);
    request["mark"]["seen_ms"] =
        admin(addr, json!({"command":"snapshot"}))["recording"]["segment_video_ms"].clone();
    assert_eq!(admin(addr, request.clone())["bookmark_queued"], version + 1);
    assert_eq!(admin(addr, request)["error"], "recording mark changed");
    let status = wait(addr, |s| {
        let b = &s["recording"]["bookmarks"];
        assert_ne!(b["last"]["state"], "failed");
        b["version"] == version + 1 && b["last"]["state"] == "saved" && b["ready"] == true
    });
    assert!(!status.to_string().contains(NOTE));
    let stamp = &status["recording"]["bookmarks"]["last"];
    assert_eq!(stamp["part"], part);
    assert_eq!(stamp["run"], run);
    assert_eq!(stamp["category"], category);
    stamp["at_ms"].as_u64().unwrap()
}

#[test]
#[ignore = "Packaged worker, synthetic 30 fps programme, local FFmpeg and a disposable profile"]
fn live_marks_survive_rollover_pause_and_a_new_recording_run() {
    let temp = tempfile::tempdir().unwrap();
    let root = std::env::var_os("ORANGE_TEST_BOOKMARK_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| temp.path().to_owned())
        .join("bookmark-fixture");
    std::fs::create_dir(&root).unwrap();
    let exe = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")));
    let mut spec = settings(&root, "portrait", 3);
    spec["container"] = json!("mp4");
    let (mut child, addr) = super::super::pattern::start_executable(
        &exe,
        &root,
        json!([]),
        json!({"session":session(),"test_pattern":{"tone":true},
            "video":{"rate":"fps30"},"recording":spec}),
    );
    let first = ready(&addr, 1, 1, 790);
    assert_eq!(first["recording"]["bookmarks"]["version"], 0);
    let mut wrong = edit(0, 1, 1, "product");
    wrong["session_id"] = json!("stale");
    assert_eq!(admin(&addr, wrong)["error"], "stale session");
    let mut invalid = edit(0, 1, 1, "product");
    invalid["mark"]["note"] = json!("no\nnewlines");
    assert_eq!(admin(&addr, invalid)["error"], "invalid recording mark");
    let mut future = edit(0, 1, 1, "product");
    future["mark"]["seen_ms"] = json!(90000);
    assert_eq!(admin(&addr, future)["error"], "recording mark expired");
    let a = mark(&addr, 0, 1, 1, "product");
    ready(&addr, 1, 2, 510);
    assert_eq!(
        admin(&addr, edit(1, 1, 1, "interaction"))["error"],
        "recording segment changed"
    );
    let b = mark(&addr, 1, 1, 2, "interaction");
    ready(&addr, 1, 2, b + 500);
    command(
        &addr,
        json!({"command":"pause_recording","paused":true,"expected_run":1}),
    );
    wait(&addr, |s| s["recording"]["state"] == "paused");
    assert_eq!(
        admin(&addr, edit(2, 1, 2, "highlight"))["error"],
        "recording inactive"
    );
    command(
        &addr,
        json!({"command":"pause_recording","paused":false,"expected_run":1}),
    );
    ready(&addr, 1, 3, 650);
    let c = mark(&addr, 2, 1, 3, "highlight");
    ready(&addr, 1, 3, c + 520);
    command(&addr, json!({"command":"stop_recording","expected_run":1}));
    wait(&addr, |s| s["recording"]["state"] == "stopped");
    assert_eq!(
        admin(&addr, edit(3, 1, 3, "review"))["error"],
        "recording inactive"
    );
    command(
        &addr,
        json!({"command":"start_recording","recording":settings(&root,"portrait",60),"expected_run":1}),
    );
    ready(&addr, 2, 1, 810);
    assert_eq!(
        admin(&addr, edit(3, 1, 1, "review"))["error"],
        "recording changed"
    );
    let d = mark(&addr, 3, 2, 1, "review");
    ready(&addr, 2, 1, d + 700);
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut child);
    let profile = root.join(crate::WORKER_PROFILE);
    let session = orange_sessions::record(&profile, 1, ID).unwrap();
    assert!(orange_sessions::record(&profile, 2, ID).is_err());
    assert_eq!(session.recording_marks.len(), 4);
    assert_eq!(session.recordings.len(), 4);
    let mut results = vec![];
    for (i, (file, m)) in session
        .recordings
        .iter()
        .zip(session.recording_marks.iter().rev())
        .enumerate()
    {
        assert!(file.complete && !file.expired);
        assert_eq!(m.path, file.path);
        assert_eq!(m.number as usize, i + 1);
        assert_eq!(m.at_ms, [a, b, c, d][i]);
        assert_eq!(m.note, NOTE);
        let original = Path::new(&m.path);
        let source = if i == 3 {
            let copy = recovery::flv_to_mp4(original, &root).unwrap();
            orange_sessions::register_copy(&profile, 1, ID, original, &copy).unwrap();
            copy.path
        } else {
            original.to_owned()
        };
        let offset = |p: &Value| (seconds(p) * 1000. - m.at_ms as f64).abs();
        let delta = packets(&source, "v")
            .iter()
            .map(offset)
            .fold(f64::INFINITY, f64::min);
        assert!(delta <= 1.01, "video clock mismatch {delta}");
        let ready = recovery::clip::prepare(&source, 0..m.at_ms + 455, || false).unwrap();
        let report = ready.summary();
        assert!(report.start_90k <= m.at_ms * 90 && m.at_ms * 90 < report.end_90k);
        let out = root.join(format!("check-{i}.mp4"));
        ready.save(&out, |_, _| false).unwrap();
        let pictures = packets(&out, "v");
        assert!(pictures.iter().map(offset).any(|error| error <= 1.01));
        let raw = decode(
            &out,
            &[
                "-an",
                "-vf",
                "scale=16:16",
                "-pix_fmt",
                "gray",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
            ],
        );
        assert_eq!(raw.len(), 256 * pictures.len());
        results.push(json!({"number":m.number,"run":m.run,"part":m.part,"category":m.category,"at_ms":m.at_ms,
            "source_error_ms":delta,"remuxed":i==3,"decoded_frames":pictures.len()}));
    }
    let mut buf = vec![];
    orange_sessions::export(&profile, 1, ID, &mut buf).unwrap();
    let diag = String::from_utf8(buf).unwrap();
    assert!(!diag.contains(NOTE) && !diag.contains("bookmark-fixture"));
    eprintln!(
        "Live bookmark evidence {}",
        json!({"marks":results,"duplicate_refused":true,"stale_session_refused":true,
        "invalid_note_refused":true,"future_clock_refused":true,"stale_segment_refused":true,"stale_run_refused":true,"paused_and_stopped_refused":true,
        "other_room_denied":true,"private_note_absent_from_status_and_export":true})
    );
}

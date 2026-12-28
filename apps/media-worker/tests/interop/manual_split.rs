//! Manually requested file boundaries must preserve every AVC and AAC
//! packet across the join. Compare against the uninterrupted RTMP output.
use super::*;

fn request(part: u32, revision: u64, cancel: bool) -> Value {
    json!({"command":"split_recording","session_id":ID,
        "edit":{"run":1,"part":part,"revision":revision,"cancel":cancel,"keep_recent":null}})
}

fn ready(addr: &str, part: u32, min_ms: u64) -> Value {
    wait(addr, |s| {
        let r = &s["recording"];
        assert_ne!(r["state"], "failed", "{r}");
        r["parts"] == part
            && r["split"]["ready"] == true
            && r["segment_video_ms"].as_u64().unwrap_or(0) > min_ms
            && s["destinations"][0]["state"] == "sending"
    })
}

fn hashes(file: &Path, track: &str) -> Vec<String> {
    packets(file, track)
        .iter()
        .map(|p| p["data_hash"].as_str().unwrap().to_owned())
        .collect()
}

fn verify_join(files: &[PathBuf], network: &Path, track: &str) -> Value {
    let pieces: Vec<_> = files.iter().map(|file| hashes(file, track)).collect();
    let all: Vec<_> = pieces.iter().flatten().collect();
    let remote = hashes(network, track);
    // A receiver may begin later or finish earlier. Require the same ordered
    // packet sequence from the first received keyframe through both joins.
    let len = remote.len().min(all.len());
    let offset = (0..pieces[0].len())
        .find(|&n| {
            let compared = len.min(all.len() - n);
            n + compared > pieces[0].len() + pieces[1].len() + 5
                && all[n..n + compared]
                    .iter()
                    .zip(&remote)
                    .all(|(a, b)| *a == b)
        })
        .unwrap_or_else(|| {
            panic!(
                "mismatch on {track}: file sizes {:?}, network {}",
                pieces.iter().map(Vec::len).collect::<Vec<_>>(),
                remote.len()
            )
        });
    let matched = len.min(all.len() - offset);
    assert!(matched > pieces[1].len() + 10);
    json!({"packet_counts":pieces.iter().map(Vec::len).collect::<Vec<_>>(),"network":remote.len(),"offset":offset,"matched":matched})
}

#[test]
#[ignore = "loopback RTMP input with a controlled three-second GOP and FFmpeg"]
fn external_split_waits_for_the_actual_upstream_keyframe() {
    let dir = tempfile::tempdir().unwrap();
    let input = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let (mut worker, addr) = start_executable(
        &exe(),
        dir.path(),
        json!([]),
        json!({"session":session(),"listen":input.to_string(),
            "recording":{"directory":dir.path(),"canvas":null,"segment_seconds":60,"container":"flv"}}),
    );
    let url = format!("rtmp://{input}/live/unused");
    let mut sender = Process(
        tool("ffmpeg")
            .args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-re",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=25",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=997:sample_rate=48000",
                "-t",
                "4.4",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-tune",
                "zerolatency",
                "-g",
                "75",
                "-sc_threshold",
                "0",
                "-c:a",
                "aac",
                "-f",
                "flv",
                &url,
            ])
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let before = wait(&addr, |s| {
        s["recording"]["split"]["ready"] == true
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 400
    });
    assert_eq!(command(&addr, request(1, 0, false))["split_revision"], 1);
    let waiting = wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1600
    });
    assert_eq!(waiting["recording"]["split"]["phase"], "waiting");
    assert_eq!(waiting["recording"]["path"], before["recording"]["path"]);
    wait_exit(&mut sender);
    wait(&addr, |s| {
        s["source"] == "idle" && s["recording"]["split"]["phase"] == "complete"
    });
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    let record = orange_sessions::record(&dir.path().join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 2);
    let frames = record
        .recordings
        .iter()
        .map(|r| {
            assert!(r.complete);
            verify(Path::new(&r.path), "320,180")
        })
        .collect::<Vec<_>>();
    assert_eq!(frames, [75, 35]);
    eprintln!(
        "External split evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"frames":frames,"fps":25,"still_waiting_ms":waiting["recording"]["duration_ms"]})
    );
}

#[test]
#[ignore = "packaged worker with loopback RTMP and FFmpeg"]
fn manual_split_preserves_stream_packets_and_bookmarks() {
    for (container, fps) in [("flv", 25), ("mp4", 30)] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let server = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let endpoint = format!("rtmp://{server}/live");
        let mut sink = receiver(&format!("{endpoint}/demo"), root, "network");
        let mut rec = settings(root, "landscape", 60);
        rec["container"] = container.into();
        let (mut worker, addr) = start_executable(
            &exe(),
            root,
            json!([{"id":"wide","server":endpoint,"stream_key":"demo","canvas":"landscape"}]),
            json!({"session":session(),"test_pattern":{"tone":true},"video":{"rate":format!("fps{fps}")},"recording":rec}),
        );
        let initial = ready(&addr, 1, 300);
        let conn = &initial["destinations"][0]["connection"];
        let epoch = &initial["recording"]["monitor_epoch"];
        let mut stale = request(1, 0, false);
        stale["session_id"] = "wrong".into();
        assert_eq!(admin(&addr, stale)["error"], "stale session");
        assert_eq!(command(&addr, request(1, 0, false))["split_revision"], 1);
        assert_eq!(command(&addr, request(1, 1, true))["split_revision"], 2);
        assert!(admin(&addr, request(1, 0, false))["error"].is_string());
        let mut marks = vec![];
        for part in 1..=2u32 {
            let s = ready(&addr, part, if part == 1 { 2250 } else { 340 });
            assert_eq!(s["destinations"][0]["connection"], *conn);
            let at = super::super::bookmarks::mark(&addr, part - 1, 1, part, "highlight");
            marks.push(at);
            let rev = u64::from(part) + 1;
            assert_eq!(
                command(&addr, request(part, rev, false))["split_revision"],
                rev + 1
            );
            assert!(admin(&addr, request(part, rev, false))["error"].is_string());
            let next = ready(&addr, part + 1, 120);
            assert_eq!(next["recording"]["split"]["phase"], "complete");
            assert_eq!(next["recording"]["split"]["from_part"], part);
            assert_eq!(next["recording"]["monitor_epoch"], *epoch);
            assert!(admin(&addr, request(part, rev + 1, false))["error"].is_string());
        }
        let end = ready(&addr, 3, 1500);
        assert_eq!(end["recording"]["run"], 1);
        assert_eq!(end["destinations"][0]["connection"], *conn);
        command(&addr, json!({"command":"shutdown"}));
        wait_exit(&mut worker);
        wait_exit(&mut sink);
        let record = orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).unwrap();
        assert_eq!(
            (
                record.recordings.len(),
                record.recording_marks.len(),
                record.recording_runs.len()
            ),
            (3, 2, 1)
        );
        let count = |event: &str| {
            record
                .events
                .iter()
                .filter(|r| r.2 == "recording" && r.3 == event)
                .count()
        };
        assert_eq!(count("recording_split_requested"), 3);
        assert_eq!(count("recording_split_cancelled"), 1);
        assert_eq!(count("recording_split_complete"), 2);
        let mut files = vec![];
        let mut summaries = vec![];
        for (i, r) in record.recordings.iter().enumerate() {
            assert!(r.complete && !r.expired);
            let path = PathBuf::from(&r.path);
            if let Some(&expected) = marks.get(i) {
                let mark = record
                    .recording_marks
                    .iter()
                    .find(|m| m.path == r.path)
                    .expect("bookmark for this file");
                assert_eq!(mark.at_ms, expected);
            }
            if container == "mp4" {
                let info = recovery::inspect(&path).unwrap();
                assert!(info.indexed && info.discarded() == 0);
            }
            summaries.push(check_file(&path, "1280,720", fps));
            files.push(path);
        }
        let mut gaps = vec![];
        for parts in summaries.windows(2) {
            let interval = parts[0]["end"].as_f64().unwrap()
                + parts[1]["first_audio"].as_f64().unwrap()
                - parts[0]["last_audio"].as_f64().unwrap();
            assert!((interval - 1024. / 48000.).abs() < 0.002, "{interval}");
            gaps.push(interval * 1000.);
        }
        let network = root.join("network.flv");
        let live = check_file(&network, "1280,720", fps);
        let video = verify_join(&files, &network, "v");
        let audio = verify_join(&files, &network, "a");
        eprintln!(
            "Manual split evidence {}",
            json!({"version":env!("CARGO_PKG_VERSION"),"container":container,"fps":fps,"parts":summaries,
            "aac_intervals_ms":gaps,"network_frames":live["frames"],"video":video,"audio":audio,"marks_ms":marks,
            "cancellation":true,"stale_denied":true,"connection_kept":true,"monitor_epoch_kept":true,"complete":2,"runs":1})
        );
    }
}

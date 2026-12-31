//! Manually requested file boundaries must preserve every AVC and AAC
//! packet across the join. Compare against the uninterrupted RTMP output.
use super::*;

#[path = "opening.rs"]
mod opening;

fn request(part: u32, revision: u64, cancel: bool) -> Value {
    json!({"command":"split_recording","session_id":ID,
        "edit":{"run":1,"part":part,"revision":revision,"cancel":cancel,"keep_recent":null}})
}

fn move_request(part: u32, revision: u64, folder: &Path) -> Value {
    json!({"command":"relocate_recording","session_id":ID,
        "edit":{"split":request(part,revision,false)["edit"],"directory":folder}})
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
    external(false, false)
}

#[test]
#[ignore = "isolated RTMP source with a three-second GOP and FFmpeg"]
fn external_directory_change_waits_for_the_next_upstream_keyframe() {
    external(true, false)
}

#[test]
#[ignore = "local RTMP input, delayed directory switch and FFmpeg"]
fn timed_external_move_uses_an_upstream_keyframe() {
    external(true, true)
}

fn delayed(mut request: Value, target: &Path) -> Value {
    request["edit"]["plan"] =
        json!({"trigger":{"kind":"after","seconds":2},"canonical":target.canonicalize().unwrap()});
    request
}

fn three_second_gop(url: &str, duration: &str) -> Process {
    Process(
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
                duration,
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
                url,
            ])
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    )
}

#[cfg(windows)]
#[test]
#[ignore = "disposable Windows MP4, external RTMP publisher and FFmpeg receiver"]
fn external_backup_waits_for_the_real_idr_and_accounts_for_skipped_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let target = root.join("private-external-backup");
    std::fs::create_dir(&target).unwrap();
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [input, output] = ports
        .each_ref()
        .map(|s| s.local_addr().unwrap().to_string());
    drop(ports);
    let endpoint = format!("rtmp://{output}/live");
    let mut sink = receiver(&format!("{endpoint}/demo"), root, "network");
    let (mut worker, addr) = start_executable(
        &exe(),
        root,
        json!([{"id":"wide","server":endpoint,"stream_key":"demo"}]),
        json!({"session":session(),"listen":input,
        "recording":{"directory":root,"canvas":null,"segment_seconds":2,"container":"mp4"}}),
    );
    let mut sender = three_second_gop(&format!("rtmp://{input}/live/unused"), "10.4");
    // A relay starts its outgoing handshake only after ingest arrives.
    // Wait for both the sink and a full source GOP before injecting the fault.
    let initial = ready(&addr, 2, 420);
    let origin = initial["destinations"][0]["source_origin_ms"]
        .as_u64()
        .unwrap();
    let first_frame = match origin {
        0..=40 => 0,
        3000..=3040 => 75,
        _ => panic!("unexpected first keyframe at {origin} ms"),
    };
    let mut edit = move_request(2, 0, &target);
    edit["edit"]["plan"] =
        json!({"trigger":{"kind":"storage_fault"},"canonical":target.canonicalize().unwrap()});
    assert_eq!(command(&addr, edit)["split_revision"], 1);
    let lock = recording_lock::lock_patch(root, &initial, 2);
    let gap = wait(&addr, |s| {
        let r = &s["recording"];
        assert_ne!(r["state"], "failed", "{r}");
        r["relocation"]["recovery"]["discarded_video"]
            .as_u64()
            .unwrap_or(0)
            >= 15
    });
    drop(lock);
    assert_eq!(gap["recording"]["state"], "waiting_keyframe");
    assert_eq!(
        gap["recording"]["relocation"]["recovery"]["requested_idr"],
        false
    );
    assert!(std::fs::read_dir(&target).unwrap().next().is_none());
    let live = ready(&addr, 4, 450);
    let timing: orange_program::recording::split::RecoveryReport =
        serde_json::from_value(live["recording"]["relocation"]["recovery"].clone()).unwrap();
    assert!(timing.valid() && !timing.requested_idr);
    assert_eq!(timing.resumed_part, Some(4));
    assert!(timing.discarded_video >= 50);
    assert_eq!(
        timing.video_interval_ms.map(u64::from),
        Some((timing.discarded_video + 1) * 40)
    );
    assert_eq!(
        live["destinations"][0]["connection"],
        initial["destinations"][0]["connection"]
    );
    wait_exit(&mut sender);
    wait(&addr, |s| s["source"] == "idle");
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    wait_exit(&mut sink);
    let profile = root.join(crate::WORKER_PROFILE);
    let log = orange_sessions::record(&profile, 1, ID).unwrap();
    assert_eq!(log.lost, 0);
    assert_eq!(log.recordings.len(), 4);
    assert_eq!(log.recording_runs.len(), 1);
    assert!(log.recordings[3].complete && !log.recordings[1].complete);
    assert_eq!(log.outputs[0].connections.total, 1);
    assert_eq!(log.outputs[0].retries, 0);
    let recorded = Path::new(&log.recordings[3].path);
    let backup = hashes(recorded, "v");
    let network = hashes(&root.join("network.flv"), "v");
    assert_eq!(network.len(), 260 - first_frame);
    let received = packets(&root.join("network.flv"), "v");
    assert!(
        received
            .windows(2)
            .all(|p| (seconds(&p[1]) - seconds(&p[0]) - 0.04).abs() < 0.001)
    );
    assert_eq!(backup.len(), 35);
    assert_eq!(backup, network[225 - first_frame..]);
    assert_eq!(verify(recorded, "320,180"), 35);
    let mut export = Vec::new();
    orange_sessions::export(&profile, 1, ID, &mut export).unwrap();
    let text = String::from_utf8(export).unwrap();
    assert!(!text.contains("private-external-backup"));
    let reports = text
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter_map(|row| row.get("recording_recovery").cloned())
        .collect::<Vec<_>>();
    assert_eq!(reports, [json!(timing)]);
    println!(
        "External storage timing {}",
        json!({"timing":timing,"network_frames":network.len(),"first_input_frame":first_frame,"matched_video_packets":backup.len(),"retries":0,"redacted":true})
    );
}

fn external(relocate: bool, timed: bool) {
    let dir = tempfile::tempdir().unwrap();
    let new_dir = dir.path().join("external-next");
    std::fs::create_dir(&new_dir).unwrap();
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
    let mut sender = three_second_gop(&url, "4.4");
    let before = wait(&addr, |s| {
        s["recording"]["split"]["ready"] == true
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 400
    });
    let edit = if relocate {
        let change = move_request(1, 0, &new_dir);
        if timed {
            delayed(change, &new_dir)
        } else {
            change
        }
    } else {
        request(1, 0, false)
    };
    assert_eq!(command(&addr, edit)["split_revision"], 1);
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
    if relocate {
        assert_eq!(
            Path::new(&record.recordings[0].path).parent(),
            Some(dir.path())
        );
        assert_eq!(
            Path::new(&record.recordings[1].path).parent(),
            Some(new_dir.as_path())
        );
    }
    eprintln!(
        "{} {}",
        if relocate {
            if timed {
                "Timed external evidence"
            } else {
                "External move evidence"
            }
        } else {
            "External split evidence"
        },
        json!({"version":env!("CARGO_PKG_VERSION"),"frames":frames,"fps":25,"still_waiting_ms":waiting["recording"]["duration_ms"]})
    );
}

#[test]
#[ignore = "packaged worker with loopback RTMP and FFmpeg"]
fn manual_split_preserves_stream_packets_and_bookmarks() {
    exercise(false, false);
}

#[test]
#[ignore = "packaged worker, disposable recording directories, loopback RTMP and FFmpeg"]
fn directory_change_preserves_stream_packets_and_bookmarks() {
    exercise(true, false);
}

#[test]
#[ignore = "packaged worker with generated audio, recording, loopback RTMP and FFmpeg"]
fn timed_move_preserves_stream_packets_and_bookmarks() {
    exercise(true, true);
}

fn exercise(relocate: bool, timed: bool) {
    for (container, fps) in [("flv", 25), ("mp4", 30)] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let target = root.join("private-next-folder");
        std::fs::create_dir(&target).unwrap();
        let boundary = |rev| {
            if relocate {
                let change = move_request(1, rev, &target);
                if timed {
                    delayed(change, &target)
                } else {
                    change
                }
            } else {
                request(1, rev, false)
            }
        };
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
        let mut stale = boundary(0);
        stale["session_id"] = "wrong".into();
        assert_eq!(admin(&addr, stale)["error"], "stale session");
        assert_eq!(command(&addr, boundary(0))["split_revision"], 1);
        assert_eq!(command(&addr, request(1, 1, true))["split_revision"], 2);
        assert!(admin(&addr, boundary(0))["error"].is_string());
        let mut marks = vec![];
        for part in 1..=2u32 {
            let s = ready(&addr, part, if part == 1 { 2250 } else { 340 });
            assert_eq!(s["destinations"][0]["connection"], *conn);
            let at = super::super::bookmarks::mark(&addr, part - 1, 1, part, "highlight");
            marks.push(at);
            let rev = u64::from(part) + 1;
            let edit = if part == 1 {
                boundary(rev)
            } else {
                request(part, rev, false)
            };
            assert_eq!(command(&addr, edit.clone())["split_revision"], rev + 1);
            assert!(admin(&addr, edit)["error"].is_string());
            if timed && part == 1 {
                let waiting = wait(&addr, |snapshot| {
                    snapshot["recording"]["duration_ms"].as_u64().unwrap_or(0)
                        > s["recording"]["duration_ms"].as_u64().unwrap() + 850
                });
                assert_eq!(waiting["recording"]["split"]["phase"], "waiting");
                assert_eq!(
                    waiting["recording"]["relocation"]["plan"]["trigger"]["seconds"],
                    2
                );
                assert_eq!(waiting["recording"]["path"], s["recording"]["path"]);
                assert!(
                    !waiting["recording"]["relocation"]
                        .to_string()
                        .contains("private-next-folder")
                );
            }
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
        if relocate {
            assert_eq!(
                count(if timed {
                    "recording_move_timed"
                } else {
                    "recording_move_requested"
                }),
                2
            );
            assert_eq!(count("recording_move_complete"), 1);
            let mut raw = Vec::new();
            orange_sessions::export(&root.join(crate::WORKER_PROFILE), 1, ID, &mut raw).unwrap();
            assert!(
                !String::from_utf8(raw)
                    .unwrap()
                    .contains("private-next-folder")
            );
        }
        assert_eq!(
            count("recording_split_requested"),
            if relocate { 1 } else { 3 }
        );
        assert_eq!(count("recording_split_cancelled"), 1);
        assert_eq!(
            count("recording_split_complete"),
            if relocate { 1 } else { 2 }
        );
        let mut files = vec![];
        let mut summaries = vec![];
        for (i, r) in record.recordings.iter().enumerate() {
            assert!(r.complete && !r.expired);
            let path = PathBuf::from(&r.path);
            assert_eq!(
                path.parent(),
                Some(if relocate && i > 0 {
                    target.as_path()
                } else {
                    root
                })
            );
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
            "{} {}",
            if relocate {
                if timed {
                    "Timed directory evidence"
                } else {
                    "Directory change evidence"
                }
            } else {
                "Manual split evidence"
            },
            json!({"version":env!("CARGO_PKG_VERSION"),"container":container,"fps":fps,"parts":summaries,
            "aac_intervals_ms":gaps,"network_frames":live["frames"],"video":video,"audio":audio,"marks_ms":marks,
            "directory_changed":relocate,"cancellation":true,"stale_denied":true,"connection_kept":true,"monitor_epoch_kept":true,"complete":2,"runs":1})
        );
    }
}

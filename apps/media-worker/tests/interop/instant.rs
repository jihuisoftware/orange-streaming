//! A rolling recording, live receiver and immediate replays share video.
//! Each mix carries a different synthetic tone so a leak is measurable.
use super::*;
use orange_program::recording::recovery;

fn edit(s: &Value, op: Value) -> Value {
    let r = &s["recording"];
    json!({"command":"instant_replay","session_id":ID,"edit":{
        "run":r["run"],"revision":r["replay"]["revision"],"seen_ms":r["replay"]["seen_ms"],"operation":op}})
}
fn apply(addr: &str, cmd: Value) {
    let revision = cmd["edit"]["revision"].as_u64().unwrap();
    let response = admin(addr, cmd);
    assert_eq!(response["replay_revision"], revision + 1, "{response}");
}
fn complete(addr: &str, number: u64) -> Value {
    wait(addr, |s| {
        let r = &s["recording"]["replay"];
        if r["count"] == number && r["saving"] == false {
            assert!(r["last"]["error"].is_null(), "{}", r["last"]["error"]);
            assert_eq!(r["last"]["registered"], true);
            return r["last"]["clip"]["number"] == number;
        }
        false
    })
}

#[test]
#[ignore = "Packaged workers, local RTMP receiver and FFmpeg. Uses a fresh temporary recording profile."]
fn instant_replays_span_recording_splits_and_keep_recording_audio_private() {
    exercise(false)
}

#[test]
#[ignore = "packaged worker, isolated storage, encoded replay and local receiver"]
fn instant_replay_tracks_a_directory_change_without_resetting_the_buffer() {
    exercise(true)
}

fn exercise(relocate: bool) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::env::var_os("ORANGE_TEST_REPLAY_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.path().into());
    for (canvas, fps, container) in [("landscape", 25, "mp4"), ("portrait", 30, "flv")] {
        let path = root.join(canvas);
        std::fs::create_dir(&path).unwrap();
        let (mut scene, _) = setup(&path);
        for (i, layer) in scene.layers.iter_mut().enumerate() {
            let Input::Media { clip } = &mut layer.input else {
                unreachable!()
            };
            clip.sends = Sends {
                stream: i == 0,
                recording: i == 1,
                monitor: i == 2,
            };
        }
        let mut cfg = config(&path, &scene, Levels::default());
        cfg["recording"]["canvas"] = json!(canvas);
        cfg["recording"]["segment_seconds"] = json!(2);
        cfg["recording"]["container"] = json!(container);
        #[cfg(windows)]
        {
            cfg["recording"]["keep_recent"] = json!(1);
        }
        cfg["video"] = json!({"rate":format!("fps{fps}")});
        let endpoint = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let url = format!("rtmp://{endpoint}/live");
        let mut receiver = receiver(&format!("{url}/clip"), &path, "public");
        let (mut worker, addr) = start_executable(
            &exe(),
            &path,
            json!([
                {"id":"public","server":url,"stream_key":"clip","canvas":canvas}
            ]),
            cfg,
        );
        let begin = wait(&addr, |s| {
            s["destinations"][0]["state"] == "sending"
                && s["recording"]["segment_video_ms"].as_u64().unwrap_or(0) >= 350
        });
        let initial = &begin["recording"]["replay"];
        assert_eq!(initial["seconds"], 0);
        assert_eq!(initial["bytes"], 0);
        let save = json!({"op":"save"});
        assert_eq!(
            admin(&addr, edit(&begin, save.clone()))["error"],
            "replay not ready"
        );
        let arm = edit(&begin, json!({"op":"enable","seconds":10}));
        let mut bad = arm.clone();
        bad["session_id"] = json!("old");
        assert_eq!(admin(&addr, bad)["error"], "stale session");
        apply(&addr, arm.clone());
        assert_eq!(admin(&addr, arm)["error"], "replay changed");
        let new_dir = path.join("replay-destination");
        if relocate {
            std::fs::create_dir(&new_dir).unwrap();
            let before = wait(&addr, |s| s["recording"]["split"]["ready"] == true);
            let r = &before["recording"];
            let change = json!({"command":"relocate_recording","session_id":ID,
                "edit":{"directory":new_dir,"split":{"run":r["run"],"part":r["parts"],"revision":r["split"]["revision"],
                "keep_recent":r["keep_recent"],"cancel":false}}});
            assert_eq!(admin(&addr, change)["split_revision"], 1);
            let moved = wait(&addr, |s| s["recording"]["split"]["phase"] == "complete");
            assert_eq!(
                moved["recording"]["replay"]["revision"],
                r["replay"]["revision"]
            );
            assert_eq!(moved["recording"]["replay"]["seconds"], 10);
        }
        let threshold = if fps == 25 { 11700 } else { 6900 };
        let ready = wait(&addr, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > threshold
                && s["recording"]["replay"]["ready"] == true
        });
        let segment = &ready["recording"];
        assert!(segment["parts"].as_u64().unwrap() > 2);
        #[cfg(windows)]
        assert!(segment["expired"].as_u64().unwrap() >= 1);
        let buffered = segment["replay"]["available_ms"].as_u64().unwrap();
        assert!((4000..10000).contains(&buffered));
        let once = edit(&ready, save.clone());
        let mut stale = once.clone();
        stale["edit"]["seen_ms"] = json!(0);
        assert_eq!(admin(&addr, stale)["error"], "replay changed");
        apply(&addr, once.clone());
        assert_eq!(admin(&addr, once)["error"], "replay changed");
        let first = complete(&addr, 1);
        let stale = edit(&first, save.clone());
        assert_eq!(
            admin(
                &addr,
                json!({"command":"pause_recording","session_id":ID,"paused":true})
            )["paused"],
            true
        );
        let paused = wait(&addr, |s| s["recording"]["state"] == "paused");
        assert_eq!(paused["recording"]["replay"]["bytes"], 0);
        assert_eq!(paused["recording"]["replay"]["ready"], false);
        assert_eq!(admin(&addr, stale)["error"], "replay changed");
        assert_eq!(
            admin(
                &addr,
                json!({"command":"pause_recording","session_id":ID,"paused":false})
            )["paused"],
            false
        );
        let resumed = wait(&addr, |s| {
            s["recording"]["replay"]["ready"] == true
                && s["recording"]["replay"]["available_ms"].as_u64().unwrap() >= 1380
        });
        assert!(
            resumed["recording"]["replay"]["available_ms"]
                .as_u64()
                .unwrap()
                < 2600
        );
        apply(&addr, edit(&resumed, save.clone()));
        let second = complete(&addr, 2);
        apply(&addr, edit(&second, json!({"op":"disable"})));
        let off = wait(&addr, |s| s["recording"]["replay"]["seconds"] == 0);
        assert_eq!(off["recording"]["replay"]["bytes"], 0);
        assert_eq!(
            off["destinations"][0]["connection"],
            begin["destinations"][0]["connection"]
        );
        admin(&addr, json!({"command":"stop_recording","session_id":ID}));
        wait(&addr, |s| s["recording"]["state"] == "stopped");
        let spec = json!({"directory":path,"canvas":canvas,"segment_seconds":30});
        let ack = admin(
            &addr,
            json!({"command":"start_recording","session_id":ID,"recording":spec}),
        );
        assert_eq!(ack["started"], true);
        let new = wait(&addr, |s| {
            s["recording"]["state"] == "recording"
                && s["recording"]["segment_video_ms"].as_u64().unwrap_or(0) > 400
        });
        assert_eq!(new["recording"]["replay"]["seconds"], 0);
        assert_eq!(
            admin(&addr, edit(&second, save.clone()))["error"],
            "recording changed"
        );
        let _ = finish(&mut worker, &addr, &path);
        wait_exit(&mut receiver);
        let history = orange_sessions::record(&path.join(crate::WORKER_PROFILE), 1, ID).unwrap();
        assert_eq!(history.saved_clips.len(), 2);
        let expired = history.recordings.iter().filter(|f| f.expired).count();
        #[cfg(windows)]
        assert!(expired >= 2);
        let network = path.join("public.flv");
        let public = audio(&network);
        let sent = packets(&network, "v");
        for pair in sent.windows(2) {
            assert!(((seconds(&pair[1]) - seconds(&pair[0])) * f64::from(fps) - 1.).abs() < 0.05);
        }
        let mut measured = vec![];
        for c in history.saved_clips.iter().rev() {
            let file = Path::new(&c.path);
            assert!(file.starts_with(&path));
            if relocate {
                assert_eq!(file.parent(), Some(new_dir.as_path()));
            }
            let info = recovery::inspect(file).unwrap();
            assert!(info.indexed && info.discarded() == 0);
            assert_eq!(info.file_bytes, c.bytes);
            assert_eq!(info.frames, c.frames);
            let tail = info.timing.tail_us().unwrap();
            assert!(
                (-2000..=23200).contains(&tail),
                "unexpected audio tail {tail}"
            );
            let video = packets(file, "v");
            assert_eq!(seconds(&video[0]), 0.);
            assert!(video[0]["flags"].as_str().unwrap().contains('K'));
            assert!(
                video.windows(2).all(
                    |w| ((seconds(&w[1]) - seconds(&w[0])) * f64::from(fps) - 1.).abs() < 0.05
                )
            );
            let matching = sent.windows(video.len()).any(|slice| {
                slice
                    .iter()
                    .zip(&video)
                    .all(|(p, q)| p["data_hash"].is_string() && p["data_hash"] == q["data_hash"])
            });
            assert!(matching);
            let raw = decode(
                file,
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
            assert_eq!(raw.len(), video.len() * 256);
            let pcm = audio(file);
            let levels = spectrum(&pcm, 4800);
            verify(levels, 2);
            let mut windows = 0;
            for at in (4800..pcm.len() - 9600).step_by(9600) {
                verify(spectrum(&pcm, at), 2);
                windows += 1;
            }
            assert!(windows > 3);
            if c.number == 1 {
                assert!((4000..=10050).contains(&c.duration_ms));
            } else {
                assert!((1250..=2700).contains(&c.duration_ms));
            }
            measured.push(json!({"number":c.number,"duration_ms":c.duration_ms,"tail_us":tail,"bytes":c.bytes,
                "frames":c.frames,"all_video_hashes_match":matching,"recording_bands":levels,"audio_windows":windows}));
        }
        let mut public_windows = 0;
        for at in (4800..public.len() - 9600).step_by(9600) {
            verify(spectrum(&public, at), 1);
            public_windows += 1;
        }
        assert!(public_windows > 25);
        eprintln!(
            "{} {}",
            if relocate {
                "Replay move evidence"
            } else {
                "Instant replay evidence"
            },
            json!({"canvas":canvas,"fps":fps,"container":container,
            "stream_frames":sent.len(),"stream_bands":spectrum(&public,4800),"stream_audio_windows":public_windows,
            "same_connection":true,"expired_segments":expired,"buffered_ms":buffered,"buffered_bytes":segment["replay"]["bytes"],
            "paused_bytes":0,"new_run_disabled":true,"duplicate_refused":true,"stale_refused":true,"clips":measured})
        );
    }
}

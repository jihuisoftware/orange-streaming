use super::pattern::{start_source, wait_exit};
use super::*;
const ID: &str = "aaaabbbbccccdddd1111222233334444";
#[path = "avc_ingest.rs"]
mod avc_ingest;
#[path = "bookmarks.rs"]
mod bookmarks;
#[path = "mp4.rs"]
mod mp4;
#[cfg(windows)]
#[path = "../../../../tools/test-support/lock-recording.rs"]
mod recording_lock;
#[cfg(any(windows, target_os = "macos"))]
#[path = "retry.rs"]
mod retry;
#[cfg(any(windows, target_os = "macos"))]
#[path = "shutdown.rs"]
mod shutdown;
#[path = "silent_link.rs"]
mod silent_link;
#[cfg(any(windows, target_os = "macos"))]
#[path = "storage_volume.rs"]
mod storage_volume;

fn session() -> Value {
    json!({"id":ID,"room_id":1,"revision":1,"actor_key":"test_pattern","title":"本机录像测试"})
}
fn settings(path: &Path, canvas: &str, seconds: u32) -> Value {
    json!({"directory":path,"canvas":canvas,"segment_seconds":seconds})
}
fn command(addr: &str, mut cmd: Value) -> Value {
    cmd["session_id"] = json!(ID);
    let res = admin(addr, cmd);
    assert!(res.get("error").is_none(), "{res}");
    res
}
fn wait(addr: &str, pred: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(45);
    loop {
        let s = admin(addr, json!({"command":"snapshot"}));
        assert_ne!(s["source"], "failed", "{s}");
        if pred(&s) {
            return s;
        }
        assert!(Instant::now() < end, "recording timeout: {s}");
        std::thread::sleep(Duration::from_millis(60));
    }
}
fn verify(path: &Path, dimensions: &str) -> usize {
    let dims = tool("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(dims.stdout).unwrap().trim(), dimensions);
    let video = packets(path, "v");
    assert_eq!(seconds(&video[0]), 0.);
    assert!(video[0]["flags"].as_str().unwrap().contains('K'));
    assert!(
        video
            .windows(2)
            .all(|pair| (seconds(&pair[1]) - seconds(&pair[0]) - 0.04).abs() < 0.001)
    );
    let decoded = decode(
        path,
        &[
            "-an",
            "-vf",
            "scale=16:16",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(decoded.len(), 256 * video.len());
    let audio = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    assert!(!audio.is_empty());
    if video.len() > 30 {
        assert!(
            audio
                .as_chunks::<2>()
                .0
                .iter()
                .any(|p| i16::from_le_bytes(*p).unsigned_abs() > 1000)
        );
    }
    video.len()
}
fn evidence(prefix: &str) -> Option<PathBuf> {
    std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").map(|dir| {
        let path = PathBuf::from(dir).join(format!(
            "recording-{prefix}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::create_dir_all(&path).unwrap();
        eprintln!("Recording evidence: {}", path.display());
        path
    })
}

#[test]
#[ignore = "requires Windows Media Foundation and FFmpeg, no real audio device"]
fn delayed_media_limits_the_wide_sum_before_encoding_and_drops_on_cut() {
    use orange_program::{
        mix::Levels,
        scene::{ImageStore, Input, Scene, media::Clip},
    };
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join(crate::WORKER_PROFILE);
    let store = ImageStore::new(&profile);
    let mut scene = Scene::new(1, "限幅".into());
    // Distinct files in phase. Both are in range, but the sum is a 49140
    // peak sine. A prematurely saturated sum would have flat tops.
    for duration in [6, 7] {
        let path = dir.path().join(format!("track-{duration}.wav"));
        assert!(
            tool("ffmpeg")
                .args([
                    "-nostdin",
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("sine=frequency=500:sample_rate=48000:duration={duration}"),
                    "-af",
                    "volume=6"
                ])
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        scene
            .add(Input::Media {
                clip: Clip::new(store.import_clip(&path).unwrap()),
            })
            .unwrap();
    }
    let mut levels = Levels::default();
    levels.effects.ceiling_db = Some(-6);
    levels.effects.media_ms = 137;
    let exe = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")));
    let (mut worker, addr) = super::pattern::start_executable(
        &exe,
        dir.path(),
        json!([]),
        json!({
            "session":session(),"scene":scene,"mix":{"levels":levels},
            "recording":settings(dir.path(),"landscape",60)
        }),
    );
    let sample = |s: &Value| s["scene"]["media_sample"].as_u64().unwrap_or(0);
    let full = wait(&addr, |s| sample(s) > 48000);
    let peaks = &full["mix"]["meter"];
    assert_eq!(peaks["clipped"], false);
    assert!(peaks["programme"].as_u64().unwrap() > 46000, "{peaks}");
    assert!(peaks["limit_reduction_percent"].as_u64().unwrap() > 60);
    assert!((16300..=16423).contains(&peaks["output"].as_u64().unwrap()));
    levels.effects.ceiling_db = Some(0);
    let rejected = admin(
        &addr,
        json!({"session_id":ID,"command":"set_levels","expected":0,"levels":levels}),
    );
    assert_eq!(rejected["error"], "invalid levels");
    levels.effects.ceiling_db = Some(-12);
    levels.effects.media_ms = 257;
    command(
        &addr,
        json!({"command":"set_levels","expected":0,"levels":levels}),
    );
    let updated = wait(&addr, |s| s["mix"]["applied_version"] == 1);
    let applied = updated["mix"]["applied_sample"].as_u64().unwrap();
    wait(&addr, |s| sample(s) > applied + 48000);
    command(
        &addr,
        json!({"command":"take_scene","expected":0,"scene":Scene::new(2,"静音画面".into())}),
    );
    let cut = wait(&addr, |s| s["scene"]["version"] == 1)["scene"]["sample_48k"]
        .as_u64()
        .unwrap();
    std::thread::sleep(Duration::from_millis(540));
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    let history = orange_sessions::record(&profile, 1, ID).unwrap();
    let path = Path::new(&history.recordings[0].path);
    let raw = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let pcm: Vec<_> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(i16::from_le_bytes)
        .collect();
    let onset = |sample: u64| {
        let offset = pcm[sample as usize + 2400..]
            .iter()
            .position(|v| v.unsigned_abs() > 2000)
            .unwrap()
            + 2400;
        offset as f64 / 48.
    };
    let start = onset(0);
    let adjusted = onset(applied);
    let mut freq = vec![];
    for t in [0, applied] {
        freq.push(
            [500., 1500., 2500.].map(|hz| super::media::amplitude(&pcm, t as usize + 24000, hz)),
        );
    }
    let tail = pcm[cut as usize + 3840..cut as usize + 15360]
        .iter()
        .map(|s| s.unsigned_abs())
        .max()
        .unwrap();
    let report = json!({"decoded_first_ms":start,"decoded_after_ms":adjusted,"delta_ms":adjusted-start,"meter":peaks,
        "applied":applied,"cut":cut,"tone_and_harmonics":freq,"tail_peak":tail});
    eprintln!("{report}");
    if let Some(root) = evidence("processing") {
        std::fs::copy(path, root.join("audio.flv")).unwrap();
        std::fs::write(root.join("results.json"), report.to_string()).unwrap();
    }
    assert!((135.0..172.0).contains(&start));
    assert!((adjusted - start - 120.).abs() < 2.);
    assert!((15500.0..17200.0).contains(&freq[0][0]));
    assert!((7600.0..8800.0).contains(&freq[1][0]));
    for f in freq {
        assert!(f[1] < f[0] * 0.02 && f[2] < f[0] * 0.02);
    }
    assert!(tail < 50);
}

#[test]
#[ignore = "requires Windows MF and FFmpeg; synthetic pulses only, no device access"]
fn programme_mix_gain_mute_restore_in_recording() {
    let dir = tempfile::tempdir().unwrap();
    let (mut worker, addr) = start_source(
        dir.path(),
        json!([]),
        json!({
            "session":session(),"test_pattern":{"tone":true},"mix":{},
            "recording":settings(dir.path(),"landscape",60)
        }),
    );
    let s = wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1500
    });
    assert!(s["mix"]["microphone"].is_null() && s["mix"]["system"].is_null());
    let mut levels = s["mix"]["levels"].clone();
    let mut transitions = vec![0usize];
    for (expected, gain, mute) in [(0, 50, false), (1, 50, true), (2, 100, false)] {
        levels["programme"]["percent"] = json!(gain);
        levels["mute_all"] = json!(mute);
        let req = json!({"command":"set_levels","expected":expected,"levels":levels});
        assert_eq!(command(&addr, req.clone())["version"], expected + 1);
        assert_eq!(command(&addr, req)["version"], expected + 1);
        let state = wait(&addr, |s| s["mix"]["applied_version"] == expected + 1);
        let at = state["mix"]["applied_sample"].as_u64().unwrap() as usize;
        assert!(at.is_multiple_of(1920));
        transitions.push(at);
        wait(&addr, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > at as u64 / 48 + 1600
        });
    }
    assert_eq!(
        admin(
            &addr,
            json!({"command":"set_levels","session_id":ID,"expected":0,"levels":levels})
        )["error"],
        "mix changed"
    );
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    let history = orange_sessions::record(&dir.path().join(crate::WORKER_PROFILE), 1, ID).unwrap();
    let path = Path::new(&history.recordings[0].path);
    let pcm = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let pcm: Vec<_> = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(i16::from_le_bytes)
        .collect();
    transitions.push(pcm.len());
    let peaks: Vec<_> = transitions
        .windows(2)
        .map(|w| {
            pcm[w[0] + 9600..w[1] - 9600]
                .iter()
                .map(|v| v.unsigned_abs())
                .max()
                .unwrap()
        })
        .collect();
    eprintln!("gain 100%, 50%, master mute, restored: {peaks:?}, samples {transitions:?}");
    assert!(peaks[0] > 3000 && peaks[2] < 10 && peaks[3] > 3000);
    assert!((0.4..0.6).contains(&(f64::from(peaks[1]) / f64::from(peaks[0]))));
    if let Some(root) = evidence("mix") {
        std::fs::copy(path, root.join("gain-mute-restore.flv")).unwrap();
        std::fs::write(
            root.join("measurements.json"),
            json!({"peaks":peaks,"sample_48k":transitions}).to_string(),
        )
        .unwrap();
    }
}
#[test]
#[ignore = "requires built avatar worker, Windows Mandarin speech, MF encoders and FFmpeg"]
fn local_character_opening_does_not_wait_for_a_network_destination() {
    let dir = tempfile::tempdir().unwrap();
    let mut launch = session();
    launch["actor_key"] = json!("orange-duck");
    let (mut worker, addr) = start_source(
        dir.path(),
        json!([]),
        json!({
            "session":launch,
            "native":{"asset":{"source":"builtin","id":"orange-duck"},"opening":"欢迎来到橙子直播工作台，这是本机录制的测试节目。"},
            "recording":settings(dir.path(),"landscape",60)
        }),
    );
    let last = wait(&addr, |s| {
        assert_ne!(s["cue"]["state"], "failed", "{}", s["cue"]);
        s["cue"]["state"] == "finished"
    });
    assert_eq!(last["destinations"], json!([]));
    assert_eq!(last["recording"]["state"], "recording");
    std::thread::sleep(Duration::from_millis(230));
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    let journal = orange_sessions::record(&dir.path().join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert!(journal.recordings[0].complete);
    let path = Path::new(&journal.recordings[0].path);
    let frames = verify(path, "1280,720");
    assert!(frames >= 35);
    eprintln!("character opening recorded with {frames} frames and audible AAC");
    if let Some(root) = evidence("character") {
        std::fs::copy(path, root.join("opening.flv")).unwrap();
    }
}

#[test]
#[ignore = "requires Windows MF encoders and FFmpeg"]
fn record_only_segments_pause_resume_and_history() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("私人 录像目录");
    std::fs::create_dir(&folder).unwrap();
    let executable = std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")));
    let (mut worker, addr) = super::pattern::start_executable(
        &executable,
        dir.path(),
        json!([]),
        json!({
            "session":session(),"test_pattern":{"tone":true},"recording":settings(&folder,"portrait",2)
        }),
    );
    // A desktop may release its pipe after starting the detached programme.
    drop(worker.0.stdin.take());
    let first = wait(&addr, |s| {
        s["recording"]["parts"].as_u64().unwrap_or(0) >= 2
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 3200
    });
    assert_eq!(first["destinations"], json!([]));
    assert_eq!(first["programme"]["video_encoders"], 1);
    assert!(first["recording"]["free_bytes"].as_u64().unwrap() > 0);
    assert_eq!(first["recording_canvas"], "portrait");
    assert_eq!(
        admin(
            &addr,
            json!({"command":"stop_recording","session_id":"old"})
        )["error"],
        "stale session"
    );
    command(&addr, json!({"command":"pause_recording","paused":true}));
    wait(&addr, |s| {
        s["recording"]["state"] == "paused" && s["recording"]["queued_bytes"] == 0
    });
    let paused = admin(&addr, json!({"command":"snapshot"}));
    std::thread::sleep(Duration::from_millis(350));
    assert_eq!(
        admin(&addr, json!({"command":"snapshot"}))["recording"]["bytes"],
        paused["recording"]["bytes"]
    );
    command(&addr, json!({"command":"pause_recording","paused":false}));
    let before = paused["recording"]["duration_ms"].as_u64().unwrap();
    wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= before + 1300
    });
    command(&addr, json!({"command":"pause_recording","paused":true}));
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    let profile = dir.path().join(crate::WORKER_PROFILE);
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert!(record.outputs.is_empty());
    assert!(record.recordings.len() >= 3);
    let first_path = Path::new(&record.recordings[0].path);
    let second_path = Path::new(&record.recordings[1].path);
    let cut = seconds(packets(first_path, "v").last().unwrap()) + 0.04;
    let last = seconds(packets(first_path, "a").last().unwrap());
    let next = cut + seconds(&packets(second_path, "a")[0]);
    let gap = next - last;
    eprintln!("AAC packet interval across split: {:.3} ms", gap * 1000.);
    assert!(
        (gap - 1024. / 48000.).abs() < 0.0011,
        "audio discontinuity at {cut}: {last} -> {next}"
    );
    let proof = evidence("only");
    for (i, file) in record.recordings.iter().enumerate() {
        assert!(file.complete);
        let path = Path::new(&file.path);
        assert!(path.starts_with(&folder));
        assert_eq!(file.bytes, std::fs::metadata(path).unwrap().len());
        let frames = verify(path, "720,1280");
        eprintln!(
            "part {}: {frames} frames, {} bytes, {} ms",
            i + 1,
            file.bytes,
            file.duration_ms
        );
        if let Some(root) = &proof {
            std::fs::copy(path, root.join(format!("part-{i}.flv"))).unwrap();
        }
    }
    let mut report = vec![];
    orange_sessions::export(&profile, 1, ID, &mut report).unwrap();
    let text = String::from_utf8(report).unwrap();
    assert!(!text.contains("私人") && !text.contains(".flv"));
    if let Some(root) = proof {
        std::fs::write(root.join("diagnostics.jsonl"), text).unwrap();
    }
}

#[test]
#[ignore = "requires Windows Media Foundation and FFmpeg"]
fn crash_leaves_completed_segment_playable_and_unfinished_part_marked() {
    let dir = tempfile::tempdir().unwrap();
    let (mut worker, addr) = start_source(
        dir.path(),
        json!([]),
        json!({
            "session":session(),"test_pattern":{"tone":true},"recording":settings(dir.path(),"landscape",2)
        }),
    );
    let state = wait(&addr, |s| {
        s["recording"]["parts"] == 2 && s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 3000
    });
    let last_seen = state["recording"]["duration_ms"].as_u64().unwrap();
    // Terminate only the test child, without issuing its graceful stop command.
    worker.0.kill().unwrap();
    worker.0.wait().unwrap();
    let profile = dir.path().join(crate::WORKER_PROFILE);
    assert!(orange_sessions::running(&profile).unwrap().is_empty());
    let history = orange_sessions::record(&profile, 1, ID).unwrap();
    assert_eq!(history.recordings.len(), 2);
    assert!(history.recordings[0].complete);
    assert!(!history.recordings[1].complete);
    let proof = evidence("crash");
    let mut frames = 0;
    for (i, part) in history.recordings.iter().enumerate() {
        let path = Path::new(&part.path);
        if i == 0 {
            frames += verify(path, "1280,720");
        } else {
            let raw = decode(
                path,
                &[
                    "-an",
                    "-vf",
                    "scale=16:16",
                    "-pix_fmt",
                    "gray",
                    "-f",
                    "rawvideo",
                ],
            );
            assert!(!raw.is_empty());
            frames += raw.len() / 256;
        }
        if let Some(root) = &proof {
            std::fs::copy(path, root.join(format!("part-{i}.flv"))).unwrap();
        }
    }
    eprintln!(
        "interrupted recording: {frames} playable frames, last reported duration {last_seen} ms"
    );
    assert!(frames >= 70);
}

#[test]
#[ignore = "requires FFmpeg local RTMP ingest"]
fn external_input_reconnect_starts_a_new_decodable_recording() {
    let dir = tempfile::tempdir().unwrap();
    let input = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let (mut worker, addr) = start_source(
        dir.path(),
        json!([]),
        json!({
            "session":session(),"listen":input.to_string(),
            "recording":{"directory":dir.path(),"canvas":null,"segment_seconds":60}
        }),
    );
    for count in 1..=2 {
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
                    "2.5",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-tune",
                    "zerolatency",
                    "-g",
                    "25",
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
        wait_exit(&mut sender);
        wait(&addr, |s| {
            s["source"] == "idle" && s["recording"]["parts"] == count
        });
    }
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    let profile = dir.path().join(crate::WORKER_PROFILE);
    let record = orange_sessions::record(&profile, 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 2);
    let proof = evidence("external");
    for (i, part) in record.recordings.iter().enumerate() {
        assert!(part.complete);
        let frames = verify(Path::new(&part.path), "320,180");
        assert!(frames > 30);
        eprintln!("input connection {i}: {frames} frames");
        if let Some(root) = &proof {
            std::fs::copy(&part.path, root.join(format!("source-{i}.flv"))).unwrap();
        }
    }
}

#[test]
#[ignore = "requires Windows MF encoders, FFmpeg loopback receiver"]
fn recording_can_fail_and_restart_without_interrupting_the_stream() {
    let dir = tempfile::tempdir().unwrap();
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let server = format!("rtmp://{addr}/live");
    let mut sink = receiver(&format!("{server}/test"), dir.path(), "healthy");
    let (mut worker, addr) = start_source(
        dir.path(),
        json!([{"id":"wide","server":server,"stream_key":"test","canvas":"landscape"}]),
        json!({"session":session(),"test_pattern":{"tone":true},"recording":settings(dir.path(),"landscape",120)}),
    );
    let first = wait(&addr, |s| {
        s["destinations"][0]["state"] == "sending"
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 1600
    });
    let connection = first["destinations"][0]["connection"].clone();
    assert_eq!(first["programme"]["video_encoders"], 1);
    command(&addr, json!({"command":"stop_recording"}));
    wait(&addr, |s| s["recording"]["state"] == "stopped");
    let invalid = dir.path().join("not-a-directory");
    std::fs::write(&invalid, b"preserve").unwrap();
    command(
        &addr,
        json!({"command":"start_recording","recording":settings(&invalid,"landscape",30)}),
    );
    let failure = wait(&addr, |s| {
        s["recording"]["state"] == "failed" && s["recording"]["can_restart"] == true
    });
    assert_eq!(failure["recording"]["fault"], "directory");
    assert_eq!(failure["recording"]["run"], 2);
    assert_eq!(std::fs::read(invalid).unwrap(), b"preserve");
    command(
        &addr,
        json!({"command":"start_recording","recording":settings(dir.path(),"landscape",30)}),
    );
    let last = wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1500
    });
    assert_eq!(last["destinations"][0]["connection"], connection);
    assert_eq!(last["recording"]["run"], 3);
    for op in ["stop_recording", "pause_recording"] {
        let mut stale = json!({"command":op,"expected_run":1,"session_id":ID});
        if op == "pause_recording" {
            stale["paused"] = true.into();
        }
        assert_eq!(admin(&addr, stale)["error"], "recording changed");
    }
    let active = admin(&addr, json!({"command":"snapshot"}));
    assert_eq!(active["recording"]["state"], "recording");
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    wait_exit(&mut sink);
    let healthy = dir.path().join("healthy.flv");
    let frames = verify(&healthy, "1280,720");
    let record = orange_sessions::record(&dir.path().join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(record.recordings.len(), 2);
    assert!(record.events.iter().any(|e| e.3 == "recording_failed"));
    assert_eq!(record.recording_runs.len(), 3);
    assert!(record.recording_runs.iter().all(|r| r.closed));
    assert_eq!(
        record.recording_runs[1].fault,
        Some(orange_program::recording::Fault::Directory)
    );
    let mut exported = vec![];
    orange_sessions::export(
        &dir.path().join(crate::WORKER_PROFILE),
        1,
        ID,
        &mut exported,
    )
    .unwrap();
    let exported = String::from_utf8(exported).unwrap();
    assert!(
        exported.contains("\"type\":\"recording_run\"")
            && exported.contains("\"fault\":\"directory\"")
    );
    assert!(
        !exported.contains("not-a-directory")
            && !exported.contains("Orange-")
            && !exported.contains("127.0.0.1")
    );
    let proof = evidence("stream");
    for (i, part) in record.recordings.iter().enumerate() {
        assert!(part.complete);
        let path = Path::new(&part.path);
        let local = verify(path, "1280,720");
        eprintln!("local part {i}: {local} frames");
        if let Some(root) = &proof {
            std::fs::copy(path, root.join(format!("part-{i}.flv"))).unwrap();
        }
    }
    if let Some(root) = proof {
        std::fs::copy(healthy, root.join("healthy.flv")).unwrap();
    }
    eprintln!("healthy stream: {frames} frames with 40ms cadence, connection {connection}");
}

#[cfg(windows)]
#[test]
#[ignore = "Windows mandatory byte-range lock on this test's new temporary recordings only"]
fn locked_recording_files_fail_without_reconnecting_the_healthy_output() {
    use orange_program::recording::{Fault, recovery};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let endpoint = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let url = format!("rtmp://{endpoint}/live");
    let mut sink = receiver(&format!("{url}/check"), dir, "healthy");
    let (mut worker, addr) = super::pattern::start_executable(
        &super::profiles::worker(),
        dir,
        json!([{"id":"one","server":url,"stream_key":"check","canvas":"landscape"}]),
        json!({"session":session(),"test_pattern":{"tone":true}}),
    );
    let state = wait(&addr, |s| s["destinations"][0]["state"] == "sending");
    let link = state["destinations"][0]["connection"].clone();
    let out = evidence("locked");
    let mut runs = vec![];
    for (index, container) in ["mp4", "flv"].into_iter().enumerate() {
        let mut selection = settings(dir, "landscape", 60);
        selection["container"] = container.into();
        selection["reserve_mib"] = 128.into();
        command(
            &addr,
            json!({"command":"start_recording","expected_run":index,"recording":selection}),
        );
        let live = wait(&addr, |s| {
            s["recording"]["state"] == "recording"
                && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1650
        });
        let path = PathBuf::from(live["recording"]["path"].as_str().unwrap())
            .canonicalize()
            .unwrap();
        assert_eq!(path.parent(), Some(dir.canonicalize().unwrap().as_path()));
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("Orange-")
        );
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        file.try_lock().unwrap();
        let deadline = Instant::now() + Duration::from_secs(6);
        let failed = loop {
            let s = admin(&addr, json!({"command":"snapshot"}));
            if s["recording"]["state"] == "failed" && s["recording"]["can_restart"] == true {
                break s;
            }
            assert!(Instant::now() < deadline, "{s}");
            std::thread::sleep(Duration::from_millis(35));
        };
        drop(file);
        assert_eq!(failed["recording"]["fault"], "write", "{failed}");
        assert_eq!(failed["destinations"][0]["connection"], link);
        let original = std::fs::read(&path).unwrap();
        let recovered = recovery::save_copy(&path, dir).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let n = verify(&recovered.path, "1280,720");
        assert!(n >= 25);
        runs.push(json!({"container":container,"code":failed["recording"]["fault"],"frames":n}));
        if let Some(root) = &out {
            std::fs::copy(recovered.path, root.join(format!("restored.{container}"))).unwrap();
        }
    }
    command(
        &addr,
        json!({"command":"start_recording","expected_run":2,"recording":settings(dir,"landscape",60)}),
    );
    let healthy = wait(&addr, |s| {
        s["recording"]["run"] == 3 && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1700
    });
    assert_eq!(healthy["destinations"][0]["connection"], link);
    assert_eq!(
        admin(
            &addr,
            json!({"command":"stop_recording","session_id":ID,"expected_run":2})
        )["error"],
        "recording changed"
    );
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    wait_exit(&mut sink);
    let count = verify(&dir.join("healthy.flv"), "1280,720");
    let db = dir.join(crate::WORKER_PROFILE);
    let history = orange_sessions::record(&db, 1, ID).unwrap();
    assert_eq!(history.outputs[0].retries, 0);
    assert_eq!(history.recording_runs.len(), 3);
    assert_eq!(history.recordings.len(), 3);
    assert!(
        history.recording_runs[..2]
            .iter()
            .all(|r| r.fault == Some(Fault::Write) && r.closed)
    );
    assert!(history.recording_runs[2].fault.is_none() && history.recordings[2].complete);
    assert!(history.recordings[..2].iter().all(|f| !f.complete));
    let final_path = Path::new(&history.recordings[2].path);
    let resumed = verify(final_path, "1280,720");
    if let Some(out) = out {
        std::fs::copy(dir.join("healthy.flv"), out.join("healthy.flv")).unwrap();
        std::fs::copy(final_path, out.join("resumed.flv")).unwrap();
        std::fs::write(out.join("result.json"),serde_json::to_vec_pretty(&json!({"runs":runs,"resumed":resumed,"network_frames":count,"network_retries":history.outputs[0].retries})).unwrap()).unwrap();
        orange_sessions::export(
            &db,
            1,
            ID,
            &mut File::create(out.join("diagnostics.jsonl")).unwrap(),
        )
        .unwrap();
    }
}

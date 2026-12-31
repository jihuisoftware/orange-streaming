use super::super::pattern::start_executable;
use super::*;
use orange_program::recording::recovery;

#[path = "highlight.rs"]
mod highlight;
#[path = "manual_split.rs"]
mod manual_split;
#[cfg(windows)]
#[path = "retention.rs"]
mod retention;

fn exe() -> PathBuf {
    std::env::var_os("ORANGE_TEST_PROGRAM_WORKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_orange-media-worker")))
}
fn spec(dir: &Path, canvas: &str, seconds: u32) -> Value {
    let mut spec = settings(dir, canvas, seconds);
    spec["container"] = "mp4".into();
    spec
}
fn reopen_as_source(file: &Path, duration: f64) {
    check_scene_playback(file, duration, true, 0);
}
fn check_scene_playback(file: &Path, duration: f64, audible: bool, first_pts_90k: u64) {
    use orange_program::scene::{ImageStore, Input, Scene, media::Clip};
    let tmp = tempfile::tempdir().unwrap();
    let store = ImageStore::new(tmp.path());
    let mut scene = Scene::new(1, "本地回放".into());
    let clip = Clip::new(store.import_clip(file).unwrap());
    scene.add(Input::Media { clip }).unwrap();
    let mut players = orange_capture::player::Players::default();
    players.sync(&store, &scene).unwrap();
    players.prepare(Duration::from_secs(10)).unwrap();
    let mut frames = Default::default();
    let mut pcm = [0; 1920];
    players.sample(0, &mut frames, &mut pcm);
    let read = players.statuses()[0].duration as f64 / 48000.;
    assert!(
        (duration - read).abs() < 0.15,
        "expected {duration}, read {read}"
    );
    // A reordered clip begins at decode time zero. Do not ask the
    // programme to show its first picture before its presentation time.
    assert_eq!(frames.contains_key(&1), first_pts_90k == 0);
    let mut peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap();
    let mut last = 0;
    for tick in 1..200 {
        std::thread::sleep(Duration::from_millis(10));
        pcm.fill(0);
        players.sample(tick * 1920, &mut frames, &mut pcm);
        let state = players.statuses().remove(0);
        assert!(state.error.is_none(), "{state:?}");
        peak = peak.max(pcm.iter().map(|s| s.unsigned_abs()).max().unwrap());
        if state.finished {
            assert_eq!(state.duration, state.position);
            assert!(last + 1920 >= state.duration, "{state:?}");
            if audible {
                assert!(peak > 1000, "no decoded test pulses");
            } else {
                assert_eq!(peak, 0, "silent cut produced sound as scene media");
            }
            eprintln!(
                "reopened {} frames of programme time, peak {peak}",
                last / 1920 + 1
            );
            return;
        }
        if !audible {
            assert_eq!(
                frames.contains_key(&1),
                tick * 3600 >= first_pts_90k,
                "unexpected scene picture at tick {tick} for first PTS {first_pts_90k}"
            );
        }
        if frames.contains_key(&1) {
            last = state.position;
        }
    }
    panic!("reimported recording never reached the end");
}
fn check_file(path: &Path, dimensions: &str, fps: usize) -> Value {
    let out = tool("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name,width,height,sample_rate,channels,r_frame_rate,duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let streams = serde_json::from_slice::<Value>(&out.stdout).unwrap()["streams"].clone();
    assert_eq!(streams[0]["codec_name"], "h264");
    assert_eq!(streams[1]["codec_name"], "aac");
    assert_eq!(
        format!("{},{}", streams[0]["width"], streams[0]["height"]),
        dimensions
    );
    let video = packets(path, "v");
    let audio = packets(path, "a");
    assert!(!audio.is_empty());
    assert!(video[0]["flags"].as_str().unwrap().contains('K'));
    assert!(
        video
            .windows(2)
            .all(|p| ((seconds(&p[1]) - seconds(&p[0])) * fps as f64 - 1.).abs() < 0.05)
    );
    let rate = streams[1]["sample_rate"]
        .as_str()
        .unwrap()
        .parse::<f64>()
        .unwrap();
    // FLV stores milliseconds. MP4 uses the exact audio sample clock.
    let tolerance = if path.extension().unwrap() == "flv" {
        rate / 1000. + 0.1
    } else {
        1.
    };
    for (i, p) in audio.iter().enumerate() {
        let delta = (seconds(p) - seconds(&audio[0])) * rate - i as f64 * 1024.;
        assert!(delta.abs() < tolerance, "AAC drift {i}: {delta}");
    }
    let pixels = decode(
        path,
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
    assert_eq!(pixels.len(), 256 * video.len());
    let pcm = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    assert!(!pcm.is_empty());
    let end = seconds(video.last().unwrap()) + 1. / fps as f64;
    let skew = (end - seconds(audio.last().unwrap()) - 1024. / rate).abs();
    assert!(skew < 0.12, "{skew}");
    json!({"streams":streams,"frames":video.len(),"audio_packets":audio.len(),"end":end,
        "first_audio":seconds(&audio[0]),"last_audio":seconds(audio.last().unwrap()),"end_delta_ms":skew*1000.})
}

#[test]
#[ignore = "Windows file-handle retention, FFmpeg and a local RTMP receiver"]
fn rolling_mp4_expires_only_its_own_segments_and_keeps_stream_continuous() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let unrelated = root.join("Orange-0000-0000-0001-00.mp4");
    std::fs::write(&unrelated, b"user file").unwrap();
    let server = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let endpoint = format!("rtmp://{server}/live");
    let mut sink = receiver(&format!("{endpoint}/demo"), root, "network");
    let mut recording = spec(root, "landscape", 2);
    recording["keep_recent"] = json!(1);
    let (mut worker, addr) = start_executable(
        &exe(),
        root,
        json!([{"id":"wide","server":endpoint,"stream_key":"demo","canvas":"landscape"}]),
        json!({"session":session(),"test_pattern":{"tone":true},"recording":recording}),
    );
    let first = wait(&addr, |s| {
        assert_ne!(s["recording"]["state"], "failed", "{s}");
        s["destinations"][0]["state"] == "sending"
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 500
    });
    let at_ms = super::bookmarks::mark(&addr, 0, 1, 1, "highlight");
    let active = wait(&addr, |s| {
        assert_ne!(s["recording"]["state"], "failed", "{s}");
        s["recording"]["parts"] == 3 && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 5400
    });
    assert_eq!(active["recording"]["expired"], 1);
    assert_eq!(active["recording"]["retention_failed"], false);
    command(&addr, json!({"command":"stop_recording"}));
    let closed = wait(&addr, |s| s["recording"]["state"] == "stopped");
    assert_eq!(closed["recording"]["expired"], 2);
    let retained = PathBuf::from(closed["recording"]["path"].as_str().unwrap());
    let kept = std::fs::read(&retained).unwrap();
    command(
        &addr,
        json!({"command":"start_recording","recording":spec(&unrelated,"landscape",60)}),
    );
    wait(&addr, |s| s["recording"]["state"] == "failed");
    command(
        &addr,
        json!({"command":"start_recording","recording":spec(root,"landscape",60)}),
    );
    let last = wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1400
    });
    assert!(last["recording"]["keep_recent"].is_null());
    assert_eq!(
        first["destinations"][0]["connection"],
        last["destinations"][0]["connection"]
    );
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    wait_exit(&mut sink);
    assert_eq!(std::fs::read(&unrelated).unwrap(), b"user file");
    assert_eq!(std::fs::read(&retained).unwrap(), kept);
    let history = orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(history.recordings.len(), 4);
    assert_eq!(history.recording_marks.len(), 1);
    assert_eq!(history.recording_marks[0].path, history.recordings[0].path);
    assert_eq!(history.recording_marks[0].at_ms, at_ms);
    assert!(history.recordings[0].expired);
    eprintln!(
        "Expired bookmark {}",
        json!({"at_ms":at_ms,"part":1,"expired":true})
    );
    let video = packets(&root.join("network.flv"), "v");
    assert!(
        video.len() > 140
            && video
                .windows(2)
                .all(|pair| (seconds(&pair[1]) - seconds(&pair[0]) - 0.04).abs() < 0.001)
    );
    let proof = evidence("rolling");
    let mut reports = vec![];
    for (i, item) in history.recordings.iter().enumerate() {
        let path = Path::new(&item.path);
        assert_eq!(item.expired, i < 2);
        assert_eq!(path.is_file(), !item.expired);
        if !item.expired {
            let report = check_file(path, "1280,720", 25);
            reports.push(report);
            if let Some(out) = &proof {
                std::fs::copy(path, out.join(format!("kept-{i}.mp4"))).unwrap();
            }
        }
    }
    let recorded = packets(&retained, "v");
    let origin = first["destinations"][0]["source_origin_ms"]
        .as_u64()
        .unwrap();
    for (i, frame) in recorded.iter().enumerate() {
        assert_eq!(
            frame["data_hash"],
            video[i + ((4000 - origin) / 40) as usize]["data_hash"]
        );
    }
    let data = json!({"continuous_frames":video.len(),"identical_video_packets":recorded.len(),"expired":2,"kept":reports});
    eprintln!("{data}");
    if let Some(out) = proof {
        std::fs::copy(root.join("network.flv"), out.join("network.flv")).unwrap();
        std::fs::write(out.join("summary.json"), data.to_string()).unwrap();
    }
}

#[test]
#[ignore = "Windows encoders, terminates only this test's isolated recorder"]
fn interrupted_files_recover_into_distinct_playable_copies_without_mutating_originals() {
    let dir = tempfile::tempdir().unwrap();
    let proof = evidence("recover");
    for format in ["mp4", "flv"] {
        let root = dir.path().join(format);
        std::fs::create_dir(&root).unwrap();
        let mut recording = settings(&root, "landscape", 2);
        recording["container"] = format.into();
        let (mut process, addr) = start_executable(
            &exe(),
            &root,
            json!([]),
            json!({
                "session":session(),"test_pattern":{"tone":true},"recording":recording
            }),
        );
        let last = wait(&addr, |s| {
            assert_ne!(s["recording"]["state"], "failed", "{s}");
            s["recording"]["parts"] == 2
                && s["recording"]["duration_ms"].as_u64().unwrap_or(0) >= 3530
        });
        let last_ms = last["recording"]["duration_ms"].as_u64().unwrap();
        #[cfg(windows)]
        assert!(recovery::inspect(Path::new(last["recording"]["path"].as_str().unwrap())).is_err());
        process.0.kill().unwrap();
        process.0.wait().unwrap();
        let profile = root.join(crate::WORKER_PROFILE);
        assert!(orange_sessions::running(&profile).unwrap().is_empty());
        let history = orange_sessions::record(&profile, 1, ID).unwrap();
        assert_eq!(history.recordings.len(), 2);
        assert!(history.recordings[0].complete && !history.recordings[1].complete);
        let complete = Path::new(&history.recordings[0].path);
        let interrupted = Path::new(&history.recordings[1].path);
        let good = recovery::inspect(complete).unwrap();
        assert_eq!(good.discarded(), 0);
        assert_eq!(good.indexed, format == "mp4");
        let before = std::fs::read(interrupted).unwrap();
        let info = recovery::inspect(interrupted).unwrap();
        assert!(!info.indexed);
        let copy = recovery::save_copy(interrupted, &root).unwrap();
        assert!(orange_sessions::register_copy(&profile, 2, ID, interrupted, &copy).is_err());
        orange_sessions::register_copy(&profile, 1, ID, interrupted, &copy).unwrap();
        let saved = orange_sessions::record(&profile, 1, ID).unwrap();
        assert_eq!(saved.copies.len(), 1);
        assert_eq!(saved.copies[0].path, copy.path.to_string_lossy());
        assert!(!saved.recordings[1].complete);
        let mut diagnostics = vec![];
        orange_sessions::export(&profile, 1, ID, &mut diagnostics).unwrap();
        assert!(
            !String::from_utf8(diagnostics)
                .unwrap()
                .contains("recovered-")
        );
        assert_eq!(copy.bytes, std::fs::metadata(&copy.path).unwrap().len());
        let first = check_file(complete, "1280,720", 25);
        let recovered = check_file(&copy.path, "1280,720", 25);
        if format == "mp4" {
            reopen_as_source(&copy.path, recovered["end"].as_f64().unwrap());
        }
        assert_eq!(recovered["frames"], info.frames);
        let playable_ms = (first["frames"].as_u64().unwrap() + info.frames) * 40;
        assert!(playable_ms + 300 >= last_ms, "{playable_ms} vs {last_ms}");
        let partial = root.join(format!("truncated.{format}"));
        std::fs::write(&partial, &before[..before.len() - 7]).unwrap();
        let fixed = recovery::save_copy(&partial, &root).unwrap();
        assert!(fixed.source.discarded() > 0);
        let trimmed = check_file(&fixed.path, "1280,720", 25);
        let again = recovery::save_copy(&partial, &root).unwrap();
        assert_ne!(fixed.path, again.path);
        assert_eq!(
            std::fs::read(&fixed.path).unwrap(),
            std::fs::read(&again.path).unwrap()
        );
        assert_eq!(std::fs::read(&partial).unwrap(), before[..before.len() - 7]);
        assert_eq!(std::fs::read(interrupted).unwrap(), before);
        assert_eq!(
            recovery::inspect(&fixed.path).unwrap().indexed,
            format == "mp4"
        );
        let data = json!({"format":format,"reported_ms":last_ms,"playable_ms":playable_ms,"original_bytes":info.file_bytes,
            "frames":info.frames,"fixed_bytes":copy.bytes,"truncated_tail":fixed.source.discarded(),"trimmed_frames":trimmed["frames"]});
        eprintln!("{data}");
        if let Some(out) = &proof {
            for (name, source) in [
                ("complete", complete),
                ("interrupted", interrupted),
                ("recovered", &copy.path),
                ("trimmed", &fixed.path),
            ] {
                std::fs::copy(source, out.join(format!("{name}.{format}"))).unwrap();
            }
            std::fs::write(out.join(format!("{format}.json")), data.to_string()).unwrap();
        }
    }
}

#[test]
#[ignore = "legacy packaged Orange media worker and FFmpeg, generated local recording only"]
fn legacy_aac_recovery_preserves_every_encoded_packet_and_native_review() {
    let old = PathBuf::from(std::env::var_os("ORANGE_TEST_LEGACY_MP4_WORKER").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (mut process, addr) = start_executable(
        &old,
        root,
        json!([]),
        json!({"session":session(),"test_pattern":{"tone":true},"recording":spec(root,"landscape",60)}),
    );
    wait(&addr, |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 4500
    });
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut process);
    let history = orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(history.recordings.len(), 1);
    let source = Path::new(&history.recordings[0].path);
    let before = std::fs::read(source).unwrap();
    let report = recovery::inspect(source).unwrap();
    assert!(report.legacy_aac_timing && report.indexed);
    let copy = recovery::save_copy(source, root).unwrap();
    assert_eq!(before, std::fs::read(source).unwrap());
    let current = recovery::inspect(&copy.path).unwrap();
    assert!(current.indexed && !current.legacy_aac_timing);
    assert_eq!(current.timing, report.timing);
    for stream in ["v", "a"] {
        let original = packets(source, stream);
        let updated = packets(&copy.path, stream);
        assert_eq!(original.len(), updated.len());
        assert!(original.len() > 100);
        for (a, b) in original.iter().zip(&updated) {
            assert!(
                a["data_hash"].is_string()
                    && a["pts_time"].is_string()
                    && a["dts_time"].is_string()
            );
            assert_eq!(a["data_hash"], b["data_hash"]);
            assert_eq!(a["pts_time"], b["pts_time"]);
            assert_eq!(a["dts_time"], b["dts_time"]);
            assert_eq!(a["flags"], b["flags"]);
        }
    }
    let result = check_file(&copy.path, "1280,720", 25);
    reopen_as_source(&copy.path, result["end"].as_f64().unwrap());
    let sync = orange_capture::player::measure_sync(&copy.path, |_| true).unwrap();
    assert!(sync.pairs.len() >= 3 && sync.missing == 0 && sync.abs_p95_ms <= 8.);
    eprintln!(
        "AAC upgrade evidence {}",
        json!({"video":current.frames,"audio":current.audio_packets,"packet_hashes_and_times_equal":true,"preserved_original":true,"pairs":sync.pairs.len(),"abs_p95_ms":sync.abs_p95_ms})
    );
}

// The generated upstream has a non-periodic white square and a short
// sound before or after it. Compare native PTS to independent presentation
// times, not the H.264 decoding order of the incoming packets.
fn compare_mark(path: &Path, early: bool) -> Value {
    use orange_program::calibration::manual::{Mark, PER_MS, suggest_onset};
    let probe = tool("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_frames",
            "-show_entries",
            "frame=pts_time",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .unwrap();
    assert!(probe.status.success());
    let times: Value = serde_json::from_slice(&probe.stdout).unwrap();
    let pts: Vec<u64> = times["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| (v["pts_time"].as_str().unwrap().parse::<f64>().unwrap() * 48000.).round() as u64)
        .collect();
    let pixels = decode(
        path,
        &[
            "-an",
            "-vf",
            "scale=16:16:flags=neighbor",
            "-pix_fmt",
            "gray",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(pixels.len(), pts.len() * 256);
    let edge = pixels
        .as_chunks::<256>()
        .0
        .iter()
        .position(|f| f[17] > 180)
        .unwrap();
    assert!((20..=30).contains(&edge));
    let at = pts[edge];
    let first = (seconds(&packets(path, "a")[0]) * 48000.).round() as i64;
    let pcm = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let onset = first
        + pcm
            .as_chunks::<2>()
            .0
            .iter()
            .position(|s| i16::from_le_bytes(*s).unsigned_abs() > 900)
            .unwrap() as i64;
    let w = orange_capture::player::SyncWindow::open(path, at + 17000, || true).unwrap();
    let video_sample = w
        .frames
        .iter()
        .find(|(_, image)| image.get_pixel(30, 18)[0] > 180)
        .unwrap()
        .0;
    let audio_sample = w.start
        + PER_MS
            * suggest_onset(&w.peaks, ((video_sample - w.start) / PER_MS) as usize).unwrap() as u64;
    let mark = Mark {
        video_sample,
        audio_sample,
    };
    let reference = Mark {
        video_sample: at,
        audio_sample: onset.try_into().unwrap(),
    };
    let expected: Vec<_> = pts
        .iter()
        .copied()
        .filter(|s| (w.start..w.end).contains(s))
        .collect();
    assert_eq!(w.frames.len(), expected.len());
    assert!(
        w.frames
            .iter()
            .zip(&expected)
            .all(|((a, _), b)| a.abs_diff(*b) <= 48)
    );
    assert!(
        at.abs_diff(video_sample) <= 48,
        "independent {at} native {video_sample}"
    );
    assert!(
        mark.audio_sample.abs_diff(reference.audio_sample) <= 4 * 48,
        "independent {reference:?} native {mark:?}"
    );
    assert!(if early {
        mark.offset_ms() < -150.
    } else {
        mark.offset_ms() > 150.
    });
    json!({"frames":w.frames.len(),"reference":reference,"mark":mark})
}

#[test]
#[ignore = "requires FFmpeg, high profile AVC with B frames and local RTMP ingest"]
fn external_avc_muxes_stereo_44100_and_preserves_composition_offsets() {
    external_replay(false);
}
#[test]
#[ignore = "packaged worker, FFmpeg and reordered external RTMP"]
fn postroll_external_keeps_contiguous_reordered_video_and_stereo() {
    external_replay(true);
}
fn external_replay(delayed: bool) {
    let dir = tempfile::tempdir().unwrap();
    let input = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let (mut worker, addr) = start_executable(
        &exe(),
        dir.path(),
        json!([]),
        json!({
            "session":session(),"listen":input.to_string(),
            "recording":{"directory":dir.path(),"canvas":null,"segment_seconds":60,"container":"mp4"}
        }),
    );
    for count in 1..=2 {
        let burst = if count == 1 {
            "aevalsrc='if(between(t,0.77,0.81),0.25*sin(2*PI*997*t),0)':s=44100"
        } else {
            "aevalsrc='if(between(t,1.23,1.27),0.25*sin(2*PI*997*t),0)':s=44100"
        };
        let mut sender = Process(
            tool("ffmpeg")
                .args([
                    "-nostdin",
                    "-v",
                    "error",
                    "-re",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=320x180:rate=25,drawbox=x=0:y=0:w=80:h=60:c=black:t=fill,drawbox=x=0:y=0:w=80:h=60:c=white:t=fill:enable='between(n,25,28)'",
                    "-f",
                    "lavfi",
                    "-i",
                    burst,
                    "-t",
                    if delayed {"5.5"}else{"2.5"},
                    "-c:v",
                    "libx264",
                    "-preset",
                    "veryfast",
                    "-profile:v",
                    "high",
                    "-bf",
                    "2",
                    "-g",
                    "25",
                    "-c:a",
                    "aac",
                    "-ar",
                    "44100",
                    "-ac",
                    "2",
                    "-f",
                    "flv",
                    &format!("rtmp://{input}/live/unused"),
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let active = wait(&addr, |s| {
            s["recording"]["parts"] == count && s["recording"]["state"] == "recording"
        });
        let edit = |s: &Value, op: Value| {
            let r = &s["recording"];
            let cache = &r["replay"];
            command(
                &addr,
                json!({"command":"instant_replay","edit":{
                    "run":r["run"],"revision":cache["revision"],"seen_ms":cache["seen_ms"],"operation":op
                }}),
            )
        };
        if count == 1 {
            assert_eq!(active["recording"]["replay"]["seconds"], 0);
            edit(&active, json!({"op":"enable","seconds":10}));
        } else {
            assert_eq!(active["recording"]["replay"]["seconds"], 10);
        }
        wait(&addr, |s| {
            s["recording"]["parts"] == count
                && s["recording"]["segment_video_ms"]
                    .as_u64()
                    .is_some_and(|v| v >= 700)
        });
        super::bookmarks::mark(&addr, count - 1, 1, count, "interaction");
        let ready = wait(&addr, |s| {
            assert_ne!(s["source"], "idle", "no usable replay before disconnect");
            let r = &s["recording"]["replay"];
            r["ready"] == true && r["available_ms"].as_u64().unwrap_or_default() >= 650
        });
        if delayed {
            edit(&ready, json!({"op":"save_after","seconds":2}));
            let armed = wait(&addr, |s| {
                s["recording"]["replay"]["collecting"]["after_ms"] == 2000
            });
            let before = armed["recording"]["replay"]["collecting"]["before_ms"]
                .as_u64()
                .unwrap();
            let saved = wait(&addr, |s| {
                let r = &s["recording"]["replay"];
                assert!(r["last"]["error"].is_null() && r["notice"].is_null(), "{r}");
                r["last"]["clip"]["number"] == count
            });
            let elapsed = saved["recording"]["replay"]["last"]["clip"]["duration_ms"]
                .as_u64()
                .unwrap();
            assert!(
                (before + 1800..=before + 2200).contains(&elapsed),
                "{before} {elapsed}"
            );
            eprintln!(
                "External postroll {}",
                json!({"before_ms":before,"after_ms":2000,"duration_ms":elapsed})
            );
        } else {
            edit(&ready, json!({"op":"save"}));
        }
        wait_exit(&mut sender);
        let idle = wait(&addr, |s| {
            assert_ne!(s["recording"]["state"], "failed", "{s}");
            s["source"] == "idle"
                && s["recording"]["parts"] == count
                && s["recording"]["replay"]["saving"] == false
        });
        let result = &idle["recording"]["replay"];
        assert_eq!(result["bytes"], 0);
        assert_eq!(
            result["last"]["registered"], true,
            "{}",
            result["last"]["error"]
        );
    }
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    let history = orange_sessions::record(&dir.path().join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(history.recordings.len(), 2);
    assert_eq!(history.recording_marks.len(), 2);
    assert_eq!(history.saved_clips.len(), 2);
    let proof = evidence(if delayed {
        "mp4-external-postroll"
    } else {
        "mp4-external"
    });
    for (i, part) in history.recordings.iter().enumerate() {
        assert!(part.complete);
        let path = Path::new(&part.path);
        if let Some(out) = &proof {
            std::fs::copy(path, out.join(format!("{i}.mp4"))).unwrap();
        }
        let data = check_file(path, "320,180", 25);
        assert_eq!(data["streams"][1]["sample_rate"], "44100");
        assert_eq!(data["streams"][1]["channels"], 2);
        let ts = tool("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v",
                "-show_entries",
                "packet=pts,dts",
                "-of",
                "json",
            ])
            .arg(path)
            .output()
            .unwrap();
        let p = serde_json::from_slice::<Value>(&ts.stdout).unwrap();
        assert!(
            p["packets"]
                .as_array()
                .unwrap()
                .windows(2)
                .any(|w| w[0]["pts"].as_i64().unwrap() > w[1]["pts"].as_i64().unwrap())
        );
        let bookmark = &history.recording_marks[1 - i];
        assert_eq!(bookmark.path, part.path);
        assert_eq!(bookmark.part, i as u32 + 1);
        let delta = p["packets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["pts"].as_u64().unwrap().abs_diff(bookmark.at_ms * 90))
            .min()
            .unwrap();
        assert!(delta < 90);
        eprintln!(
            "RTMP bookmark {}",
            json!({"part":bookmark.part,"at_ms":bookmark.at_ms,"nearest_pts_error_90k":delta,"reordered":true})
        );
        let replay = &history.saved_clips[1 - i];
        assert_eq!(replay.number as usize, i + 1);
        let saved = Path::new(&replay.path);
        let info = recovery::inspect(saved).unwrap();
        assert!(info.indexed && info.discarded() == 0);
        assert_eq!(info.timing.audio_rate, Some(44100));
        let tail = info.timing.tail_us().unwrap();
        assert!((-3000..=26220).contains(&tail), "audio tail {tail}");
        let first_audio = info.timing.audio.first_pts_us.unwrap();
        let first_video = info.timing.video.first_pts_us.unwrap();
        assert!((0..=25000).contains(&(first_audio - first_video)));
        let audio = decode(saved, &["-vn", "-ac", "2", "-ar", "44100", "-f", "s16le"]);
        assert!(!audio.is_empty());
        let meta = tool("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "a",
                "-show_entries",
                "stream=channels",
                "-of",
                "csv=p=0",
            ])
            .arg(saved)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(meta.stdout).unwrap().trim(), "2");
        let pictures = packets(saved, "v");
        assert!(pictures[0]["flags"].as_str().unwrap().contains('K'));
        let original = packets(path, "v");
        assert!(original.windows(pictures.len()).any(|w| {
            w.iter()
                .zip(&pictures)
                .all(|(a, b)| a["data_hash"].is_string() && a["data_hash"] == b["data_hash"])
        }));
        let pixels = decode(
            saved,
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
        assert_eq!(pixels.len(), pictures.len() * 256);
        eprintln!(
            "External replay evidence {}",
            json!({"part":i+1,"decoded_frames":pictures.len(),"stereo_44100":true,"cleared_on_disconnect":true,"duration_ms":replay.duration_ms,"tail_us":tail,"first_audio_delay_us":first_audio-first_video,"all_video_hashes_match":true})
        );
        let mark = compare_mark(path, i == 0);
        highlight::verify_reordered(path, i);
        eprintln!("External mark {mark}");
        eprintln!("connection {i} {data}");
    }
}

#[test]
#[ignore = "Windows Media Foundation and FFmpeg"]
fn fragmented_mp4_switches_segments_and_resumes_on_a_keyframe() {
    let dir = tempfile::tempdir().unwrap();
    let proof = evidence("mp4");
    for fps in [25, 30] {
        let root = dir.path().join(format!("场次-{fps}"));
        std::fs::create_dir(&root).unwrap();
        let (mut process, addr) = start_executable(
            &exe(),
            &root,
            json!([]),
            json!({
                "session":session(),"test_pattern":{"tone":true},
                "video":{"rate":format!("fps{fps}")},
                "recording":spec(&root,"portrait",2)
            }),
        );
        let initial = wait(&addr, |s| {
            assert_ne!(s["recording"]["state"], "failed", "{s}");
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 3100
        });
        assert_eq!(initial["recording"]["container"], "mp4");
        command(&addr, json!({"command":"pause_recording","paused":true}));
        wait(&addr, |s| {
            s["recording"]["state"] == "paused" && s["recording"]["queued_bytes"] == 0
        });
        std::thread::sleep(Duration::from_millis(300));
        let paused = admin(&addr, json!({"command":"snapshot"}));
        let offset = paused["recording"]["duration_ms"].as_u64().unwrap();
        command(&addr, json!({"command":"pause_recording","paused":false}));
        wait(&addr, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > offset + 1250
        });
        command(&addr, json!({"command":"shutdown"}));
        wait_exit(&mut process);
        let history = orange_sessions::record(&root.join(crate::WORKER_PROFILE), 1, ID).unwrap();
        assert_eq!(history.recordings.len(), 3);
        let mut results = vec![];
        for (i, part) in history.recordings.iter().enumerate() {
            let path = Path::new(&part.path);
            assert!(part.complete && path.extension().unwrap() == "mp4");
            let summary = recovery::inspect(path).unwrap();
            assert!(summary.indexed && summary.discarded() == 0);
            assert_eq!(part.bytes, std::fs::metadata(path).unwrap().len());
            if let Some(out) = &proof {
                std::fs::copy(path, out.join(format!("{fps}-{i}.mp4"))).unwrap();
            }
            let data = check_file(path, "720,1280", fps);
            if i == 0 {
                reopen_as_source(path, data["end"].as_f64().unwrap());
            }
            eprintln!("{fps} part {i} {data}");
            results.push(data);
        }
        let delta = results[0]["end"].as_f64().unwrap()
            + results[1]["first_audio"].as_f64().unwrap()
            - results[0]["last_audio"].as_f64().unwrap();
        assert!((delta - 1024. / 48000.).abs() < 0.002, "{delta}");
        if let Some(out) = &proof {
            std::fs::write(
                out.join(format!("{fps}.json")),
                serde_json::to_vec_pretty(&results).unwrap(),
            )
            .unwrap();
        }
    }
}

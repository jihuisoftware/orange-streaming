use super::{
    pattern::start_executable,
    profiles::{ID, config, finish, wait, worker},
    *,
};
use orange_program::{
    calibration::Report,
    mix::Levels,
    video::{Profile, Rate, Resolution},
};
pub(super) fn evidence(name: &str) -> Option<PathBuf> {
    std::env::var_os("ORANGE_TEST_NATIVE_EVIDENCE").map(|base| {
        let out = PathBuf::from(base).join(format!(
            "sync-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::create_dir_all(&out).unwrap();
        eprintln!("Calibration evidence: {}", out.display());
        out
    })
}
pub(super) fn independent(path: &Path, report: &Report) -> Vec<(u64, f64)> {
    let frames = packets(path, "v");
    let audio = packets(path, "a");
    let image = decode(
        path,
        &[
            "-an",
            "-vf",
            "scale=16:16:flags=neighbor",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
        ],
    );
    let pixels = image.as_chunks::<256>().0;
    let pcm = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let pcm = pcm.as_chunks::<2>().0;
    let mut events = vec![];
    for n in 1..pixels.len() {
        if pixels[n][248] < 180 || pixels[n - 1][248] >= 180 {
            continue;
        }
        let time = seconds(&frames[n]);
        let point = ((time - seconds(&audio[0])) * 48000.).round() as usize;
        if point < 24000 || point + 24000 >= pcm.len() {
            continue;
        }
        let first = pcm[point - 24000..point + 24000]
            .iter()
            .position(|s| i16::from_le_bytes(*s).unsigned_abs() > 900)
            .expect("tone");
        let delay = (first as f64 - 24000.) / 48.;
        let entry = report
            .pairs
            .iter()
            .find(|p| (p.flash_sample as f64 - time * 48000.).abs() < 60.)
            .expect("flash was not paired");
        assert!(
            (entry.offset_ms - delay).abs() < 6.,
            "{} vs {delay}",
            entry.offset_ms
        );
        events.push(((time * 48000.).round() as u64, delay));
    }
    assert!(events.len() >= 15, "{}", events.len());
    events
}

// Decode short windows only in the variable-offset fixture. A long recording
// can have thousands of reference pulses and follows its own endurance path.
fn inspect_marks(path: &Path, events: &[(u64, f64)]) -> Value {
    use orange_capture::player::SyncWindow;
    use orange_program::calibration::manual::{Mark, Marks, PER_MS, suggest_onset};
    let mut marks = Marks::default();
    let mut windows = vec![];
    let result = tool("ffprobe")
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
    assert!(result.status.success());
    let decoded: Value = serde_json::from_slice(&result.stdout).unwrap();
    let frames: Vec<_> = decoded["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["pts_time"].as_str().unwrap().parse::<f64>().unwrap() * 48000.).round() as u64)
        .collect();
    for &(center, delay) in events {
        let clip = SyncWindow::open(path, center + 731, || true).unwrap();
        let white =
            |p: &image::RgbaImage| p.get_pixel(p.width() / 2, p.height() * 15 / 16)[0] > 180;
        let stamp = clip
            .frames
            .windows(2)
            .filter(|s| !white(&s[0].1) && white(&s[1].1))
            .map(|s| s[1].0)
            .min_by_key(|t| t.abs_diff(center))
            .expect("missing visible edge");
        assert!(
            stamp.abs_diff(center) <= 48,
            "native video {stamp}, FFmpeg {center}"
        );
        let guess = suggest_onset(&clip.peaks, ((stamp - clip.start) / PER_MS) as usize)
            .expect("missing onset");
        let m = Mark {
            video_sample: stamp,
            audio_sample: clip.start + guess as u64 * PER_MS,
        };
        assert!(
            (m.offset_ms() - delay).abs() < 4.,
            "manual {} vs {delay}",
            m.offset_ms()
        );
        marks.insert(m).unwrap();
        // A seek into 30 fps media must not lose every sixth frame to the
        // 25 Hz playback cadence. Compare the complete decoded PTS sequence.
        let expected: Vec<u64> = frames
            .iter()
            .copied()
            .filter(|t| (clip.start..clip.end).contains(t))
            .collect();
        assert_eq!(clip.frames.len(), expected.len(), "frame count at {center}");
        assert!(
            clip.frames
                .iter()
                .zip(&expected)
                .all(|((t, _), e)| t.abs_diff(*e) <= 48)
        );
        // An earlier native seek at this position can report premature EOF.
        // Regular paused playback must also get a frame after stepping back.
        let mut player = orange_capture::player::Review::open(path, clip.start).unwrap();
        let first = player.read().unwrap().unwrap();
        assert_eq!(first.start, clip.start);
        assert!(first.image.is_some());
        windows.push(json!({"ffmpeg_video_sample":center,"ffmpeg_offset_ms":delay,
            "start":clip.start,"end":clip.end,"frames":expected.len(),"peak_bins":clip.peaks.len()}));
    }

    let summary = marks.summary().unwrap();
    assert_eq!(summary.marks.len(), events.len());
    assert!((summary.abs_p95_ms - 200.).abs() < 4.);
    let start = SyncWindow::open(path, 0, || true).unwrap();
    let tail = SyncWindow::open(path, start.duration - 1, || true).unwrap();
    assert_eq!(start.start, 0);
    assert_eq!(tail.end, start.duration);
    assert!(SyncWindow::open(path, 3 * 48000, || false).is_err());
    json!({"manual":summary,"windows":windows,"first_frames":start.frames.len(),"last_frames":tail.frames.len(),"cancelled":true})
}
#[test]
#[ignore = "Windows native decoding and FFmpeg cross-check"]
fn mp4_reference_measures_both_directions_and_live_adjustment() {
    let proof = evidence("reference");
    for rate in [Rate::Fps25, Rate::Fps30] {
        let spec = Profile {
            rate,
            resolution: Resolution::P540,
            ..Default::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = config(dir.path(), &spec);
        cfg["recording"]["container"] = "mp4".into();
        cfg["test_pattern"] = json!({"tone":true});
        cfg["mix"] = json!({});
        let (mut p, addr) = start_executable(&worker(), dir.path(), json!([]), cfg);
        let until = |ms: u64| {
            wait(&addr, |s| {
                s["recording"]["duration_ms"].as_u64().unwrap_or_default() > ms
            })
        };
        let set = |v: u64, audio: u16, picture: u16| {
            let mut levels = Levels::default();
            levels.effects.media_ms = audio;
            levels.effects.test_video_ms = picture;
            let ack = admin(
                &addr,
                json!({"command":"set_levels","session_id":ID,"expected":v,"levels":levels}),
            );
            assert_eq!(ack["version"], v + 1, "{ack}");
            wait(&addr, |s| s["mix"]["applied_version"] == v + 1)
        };
        until(6200);
        let a = set(0, 200, 0);
        until(12200);
        let b = set(1, 0, 200);
        until(18500);
        let file = finish(&mut p, &addr, dir.path(), &spec);
        let name = rate.fps();
        if let Some(out) = &proof {
            std::fs::copy(&file, out.join(format!("{name}.mp4"))).unwrap();
        }
        let mut progress = 0;
        let report = orange_capture::player::measure_sync(&file, |percent| {
            assert!(percent >= progress);
            progress = percent;
            true
        })
        .unwrap();
        eprintln!("{name} fps report {report:?}");
        assert!(progress >= 99);
        assert!(!report.truncated && report.pairs.len() >= 17);
        assert!((report.abs_p95_ms - 200.).abs() < 6.);
        assert!(report.change_ms.unwrap() < -190.);
        let mut counts = [0; 3];
        for pair in &report.pairs {
            let i = if pair.flash_sample < a["mix"]["applied_sample"].as_i64().unwrap() {
                0
            } else if pair.flash_sample < b["mix"]["applied_sample"].as_i64().unwrap() {
                1
            } else {
                2
            };
            counts[i] += 1;
            assert!((pair.offset_ms - [0., 200., -200.][i]).abs() < 6.);
        }
        assert!(counts.iter().all(|n| *n >= 5));
        let events = independent(&file, &report);
        let manual = inspect_marks(&file, &events);
        if let Some(out) = &proof {
            std::fs::write(
                out.join(format!("{name}-marks.json")),
                serde_json::to_vec_pretty(&manual).unwrap(),
            )
            .unwrap();
        }
        assert!(orange_capture::player::measure_sync(&file, |_| false).is_err());
        if let Some(out) = &proof {
            std::fs::write(
                out.join(format!("{name}.json")),
                serde_json::to_vec_pretty(&report).unwrap(),
            )
            .unwrap();
        }
    }
}

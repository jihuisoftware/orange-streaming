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
pub(super) fn independent(path: &Path, report: &Report) {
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
    let mut seen = 0;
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
        seen += 1;
    }
    assert!(seen >= 15, "{seen}");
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
        independent(&file, &report);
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

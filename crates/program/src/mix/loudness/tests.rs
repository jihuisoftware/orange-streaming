use super::*;

fn tone(steps: usize, hz: f64, peak: f64) -> Vec<i16> {
    (0..steps * STEP)
        .map(|n| {
            let radians = std::f64::consts::TAU * hz * n as f64 / f64::from(RATE);
            (peak * radians.sin()).round() as i16
        })
        .collect()
}

#[test]
fn mono_reference_windows_are_complete_and_frame_rate_independent() {
    let pcm = tone(30, 997., 32768. * 0.1);
    let mut m = Analyzer::default();
    let early = m.push(&pcm[..4 * STEP - 1]);
    assert_eq!(early.tenths, 3);
    assert_eq!(
        (early.momentary, early.short, early.integrated),
        (None, None, None)
    );
    let first = m.push(&pcm[4 * STEP - 1..4 * STEP]);
    assert_eq!(first.momentary, Some(-230));
    assert_eq!(first.integrated, Some(-230));
    assert_eq!(first.short, None);
    assert_eq!(m.push(&pcm[4 * STEP..30 * STEP - 1]).short, None);
    let complete = m.push(&pcm[30 * STEP - 1..]);
    assert_eq!(complete.short, Some(-230));
    assert_eq!(complete.max_short, Some(-230));
    for size in [1600, 1920, 997, 4800] {
        let mut split = Analyzer::default();
        for chunk in pcm.chunks(size) {
            split.push(chunk);
        }
        assert_eq!(split.reading, complete);
    }
    let quiet = m.push(&vec![0; 34 * STEP]);
    assert_eq!((quiet.momentary, quiet.short), (None, None));
    assert_eq!(quiet.max_short, complete.max_short);
    assert!(quiet.integrated.is_some());
}

#[test]
fn relative_gate_reconsiders_earlier_blocks_and_rejects_silence() {
    let mut g = Gate::default();
    assert_eq!(g.add(0.), None);
    assert_eq!(g.add(1e-8), None);
    for _ in 0..30 {
        assert_eq!(g.add(1e-5), Some(-507));
    }
    assert_eq!(g.add(0.1), Some(-107));
    for _ in 0..500 {
        g.add(1e-5);
    }
    assert_eq!(g.absolute.count, 531);
    assert_eq!(g.bins.len(), BINS);
}

#[test]
fn measurements_do_not_touch_audio_or_delay_buffers() {
    use crate::mix::{InputBlock, Levels, Router};
    let mut router = Router::default();
    let mut levels = Levels::default();
    levels.routes.monitor.microphone = false;
    levels.routes.recording.microphone = false;
    levels.effects.mic_ms = 40;
    let mut mic = InputBlock {
        reset: false,
        ..InputBlock::<1920>::default()
    };
    let reference = tone(4, 1000., 4000.);
    for frame in reference.as_chunks::<1920>().0 {
        mic.pcm.copy_from_slice(frame);
        router.mix(levels, &[[0; 1920]; 3], None, &mic, &InputBlock::default());
    }
    router.reset_loudness();
    let next = router.mix(
        levels,
        &[[0; 1920]; 3],
        None,
        &InputBlock {
            reset: false,
            ..Default::default()
        },
        &InputBlock::default(),
    );
    assert_eq!(next.stream.pcm, mic.pcm);
    assert_eq!(next.recording.pcm, [0; 1920]);
    assert_eq!(next.stream.meter.loudness, Some(Reading::default()));
}

#[test]
fn typed_reports_reject_mismatched_clocks_and_private_fields() {
    let old = serde_json::to_value(crate::mix::Meter::default()).unwrap();
    assert!(old.get("loudness").is_none());
    assert!(
        serde_json::from_value::<crate::mix::Meter>(old)
            .unwrap()
            .loudness
            .is_none()
    );
    let r = Reading {
        tenths: 300,
        ..Default::default()
    };
    let mut report = Report {
        finished: true,
        stream: r,
        recording: r,
        monitor: r,
    };
    assert!(report.valid());
    let mut json = serde_json::json!(report);
    json["recording"]["name"] = "private".into();
    assert!(serde_json::from_value::<Report>(json).is_err());
    report.stream.tenths += 1;
    assert!(!report.valid());
    report.stream = r;
    report.monitor.integrated = Some(-800);
    assert!(!report.valid());
}

#[test]
#[ignore = "requires FFMPEG_BIN and the ebur128 filter"]
fn mono_loudness_matches_independent_ffmpeg_windows() {
    use std::{path::PathBuf, process::Command};
    let ffmpeg = PathBuf::from(std::env::var_os("FFMPEG_BIN").unwrap())
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("mono.s16");
    let mut m = Analyzer::default();
    let mut expected = Vec::new();
    let mut bytes = Vec::new();
    for (hz, peak) in [
        (997., 3277.),
        (60., 800.),
        (4800., 8200.),
        (250., 20.),
        (997., 0.),
    ] {
        let pcm = tone(40, hz, peak);
        bytes.extend(pcm.iter().flat_map(|n| n.to_le_bytes()));
        for chunk in pcm.as_chunks::<STEP>().0 {
            expected.push(m.push(chunk));
        }
    }
    std::fs::write(&file, bytes).unwrap();
    let out = Command::new(ffmpeg)
        .args([
            "-nostdin", "-v", "error", "-f", "s16le", "-ar", "48000", "-ac", "1", "-i",
        ])
        .arg(&file)
        .args([
            "-af",
            "ebur128=metadata=1,ametadata=print:file=-",
            "-f",
            "null",
            "-",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let metadata = String::from_utf8(out.stdout).unwrap();
    for key in ["M", "S", "I"] {
        let prefix = format!("lavfi.r128.{key}=");
        let reference: Vec<f64> = metadata
            .lines()
            .filter_map(|s| s.strip_prefix(&prefix))
            .map(|s| s.parse().unwrap())
            .collect();
        assert_eq!(reference.len(), expected.len());
        let mut count = 0;
        let mut max_error = 0_f64;
        for (r, v) in expected.iter().zip(reference) {
            let actual = match key {
                "M" => r.momentary,
                "S" => r.short,
                _ => r.integrated,
            };
            let warmup = if key == "S" { 30 } else { 4 };
            if r.tenths < warmup {
                assert_eq!(actual, None);
                continue;
            }
            // FFmpeg can emit NaN for a zero-energy rolling sum after
            // nonzero audio. Accept that only inside the known silence.
            if !v.is_finite() || v < -100. {
                assert!(key != "I" && r.tenths >= 160 + warmup, "{key} {v} {r:?}");
                assert!(actual.is_none_or(|n| n <= -1000), "{key} {v} {r:?}");
                continue;
            }
            let value = actual.unwrap_or_else(|| panic!("{key} {v} {r:?}"));
            let error = (f64::from(value) / 10. - v).abs();
            assert!(error <= 0.15, "{key} {v} {r:?}");
            max_error = max_error.max(error);
            count += 1;
        }
        assert!(count >= 130);
        eprintln!("Loudness {key} compared {count} windows, maximum error {max_error:.3} LU");
    }
}

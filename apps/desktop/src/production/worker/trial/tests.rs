use super::*;
#[test]
fn probe_has_no_access_to_real_sources() {
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Options {
            canvas,
            ..Default::default()
        }
        .config(dir.path(), &nonce().unwrap())
        .unwrap();
        assert!(cfg["destinations"].as_array().unwrap().is_empty());
        for key in ["captures", "native", "scene_host", "mix", "local_backup"] {
            assert!(cfg.get(key).is_none());
        }
        assert_eq!(cfg["scene"]["layers"][0]["input"]["kind"], "pattern");
        assert_eq!(cfg["scene"]["layers"].as_array().unwrap().len(), 1);
        assert_eq!(cfg["recording"]["canvas"], canvas.key());
        assert_ne!(cfg["control_token"], cfg["stream_key"]);
        assert_eq!(cfg["listen"], "127.0.0.1:0");
    }
}

#[test]
fn frame_work_is_a_cumulative_snapshot_tied_to_one_fps_report() {
    let mut metrics = Metrics::default();
    let work = FrameWork {
        frames: 26,
        over_budget: 2,
        peak_us: 45000,
        inputs_us: 4000,
        composition_us: 11000,
        publish_us: 42000,
    };
    let mut snapshot = json!({"programme":{"frame":25,"actual_fps":25.0,"frame_work":work}});
    snapshot["programme"]["peak_frame"] =
        json!({"frame":24,"inputs_us":4000,"composition_us":6000,"publish_us":35000});
    for _ in 0..4 {
        metrics.observe(&snapshot).unwrap();
    }
    assert_eq!(metrics.fps, [25.]);
    assert_eq!(metrics.work, Some(work));
    assert_eq!(metrics.peak.unwrap().frame, 24);
    snapshot["programme"]["frame"] = 50.into();
    metrics.observe(&snapshot).unwrap();
    assert_eq!(metrics.work, None);
    assert!(metrics.peak.is_none());
    snapshot["programme"]["frame"] = 75.into();
    snapshot["programme"]["frame_work"]["frames"] = 76.into();
    snapshot["programme"]["frame_work"]["over_budget"] = 77.into();
    metrics.observe(&snapshot).unwrap();
    assert_eq!(metrics.work, None);
    snapshot["programme"]["frame"] = 100.into();
    snapshot["programme"]["frame_work"]["frames"] = 101.into();
    snapshot["programme"]["frame_work"]["over_budget"] = 3.into();
    metrics.observe(&snapshot).unwrap();
    assert_eq!(metrics.work.unwrap().frames, 101);
    assert_eq!(metrics.fps.len(), 4);
}

#[test]
fn decision_checks_live_progress_sync_and_frame_rate_independently() {
    let opts = Options::default();
    let mut metrics = Metrics {
        pictures: 45,
        last_preview: Some(480000),
        fps: vec![25.; 9],
        ..Default::default()
    };
    let mut report = Report {
        minutes: vec![],
        duration_ms: 10016,
        truncated: false,
        flashes: 10,
        tones: 10,
        pairs: (1..=9)
            .map(|i| orange_program::calibration::Measurement {
                flash_sample: i * 48000,
                offset_ms: 1.,
            })
            .collect(),
        median_ms: 1.,
        abs_p95_ms: 100.,
        change_ms: Some(0.),
        missing: 0,
    };
    assert!(metrics.verdict(opts, &report).is_none());
    report.abs_p95_ms = 100.01;
    assert!(metrics.verdict(opts, &report).is_some());
    report.abs_p95_ms = 5.;
    report.missing = 1;
    assert!(metrics.verdict(opts, &report).is_some());
    report.missing = 0;
    metrics.fps = vec![20.; 9];
    assert!(metrics.verdict(opts, &report).is_some());
    metrics.fps = vec![25.; 6];
    assert!(metrics.verdict(opts, &report).is_some());
    metrics.fps = vec![23.75; 7];
    assert!(metrics.verdict(opts, &report).is_none());
    metrics.fps = vec![23.749; 7];
    assert!(metrics.verdict(opts, &report).is_some());
    metrics.fps = vec![25.; 9];
    metrics.last_preview = Some(240000);
    assert!(metrics.verdict(opts, &report).is_some());
}

#[test]
fn trial_only_writes_to_fresh_paths_and_rejects_unexpected_arguments() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("中文 路径.json");
    fs::write(&path, b"retain").unwrap();
    assert!(save_report(&path, &json!({})).is_err());
    assert!(cli([path.clone().into_os_string()].into_iter()).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"retain");
    let other = root.path().join("another.json");
    let video = other.with_extension("mp4");
    fs::write(&video, b"retain").unwrap();
    for arg in ["--keep-sample", "--camera", "--destination", "--model"] {
        assert!(cli([other.clone().into_os_string(), arg.into()].into_iter()).is_err());
    }
    assert!(!other.exists());
    assert_eq!(fs::read(video).unwrap(), b"retain");
    assert!(
        run(
            &root.path().join("missing"),
            Options::default(),
            root.path(),
            &AtomicBool::new(true),
            |_, _| panic!()
        )
        .is_err()
    );
    assert_eq!(root.path().read_dir().unwrap().count(), 2);
}

#[test]
fn reconnect_requires_dual_one_choice_and_unused_second_segment() {
    let root = tempfile::tempdir().unwrap();
    let report = root.path().join("trial.json");
    let second = received_path(&report, Canvas::Portrait, 1);
    assert_eq!(second, root.path().join("trial.portrait.2.mp4"));
    fs::write(&second, b"retain").unwrap();
    for args in [
        "--reconnect-landscape",
        "--dual-loopback --reconnect-landscape --reconnect-portrait",
        "--dual-loopback --reconnect-portrait --reconnect-portrait",
        "--dual-loopback --reconnect-portrait --keep-sample",
    ] {
        assert!(
            cli(std::iter::once(report.clone().into_os_string())
                .chain(args.split_whitespace().map(Into::into)))
            .is_err()
        );
        assert!(!report.exists());
    }
    assert_eq!(fs::read(second).unwrap(), b"retain");
    assert_eq!(root.path().read_dir().unwrap().count(), 1);
}

#[test]
fn dual_cli_requires_fresh_paths_for_all_three_samples() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("test.json");
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        let other = received_path(&path, canvas, 0);
        fs::write(&other, b"existing").unwrap();
        assert!(
            cli([
                path.clone().into_os_string(),
                "--dual-loopback".into(),
                "--keep-sample".into()
            ]
            .into_iter())
            .is_err()
        );
        assert_eq!(fs::read(&other).unwrap(), b"existing");
        assert!(!path.exists() && !path.with_extension("mp4").exists());
        fs::remove_file(other).unwrap();
    }
}

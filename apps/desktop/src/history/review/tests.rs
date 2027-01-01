use super::*;
use serde_json::json;
use std::fs;

#[test]
fn short_audio_peaks_survive_combined_presentation_and_expire_by_media_time() {
    let mut peaks = Peaks::default();
    peaks.present(SECOND, 4200);
    peaks.present(SECOND + STEP, 0);
    assert_eq!(peaks.recent(SECOND + 2 * STEP), 4200);
    peaks.present(SECOND + 3 * STEP, 1100);
    assert_eq!(peaks.recent(SECOND + SECOND / 5 - 1), 4200);
    assert_eq!(peaks.recent(SECOND + SECOND / 5), 1100);
    assert_eq!(peaks.recent(2 * SECOND), 0);
    assert!(peaks.0.is_empty());
}

#[test]
fn timeline_does_not_wrap_after_a_day() {
    assert_eq!(clock(48 * 3_723_456), "01:02:03.456");
    assert_eq!(clock(48 * 90_000_000), "25:00:00.000");
}
#[test]
fn capture_review_checks_the_saved_size_before_opening_a_decoder() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("changed.mp4");
    fs::write(&path, b"changed file").unwrap();
    let mut panel = Panel::default();
    panel.inspect_segment(&Default::default(), &path, 3200, 10);
    let player = panel.player.as_ref().unwrap();
    assert!(player.request.inspect && player.request.paused && !player.request.sound);
    let start = Instant::now();
    loop {
        if let Some(error) = player.state.lock().unwrap().error {
            assert!(error.contains("大小发生变化"));
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(4));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn invalid_selection_does_not_create_an_output_device() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.mp4");
    fs::write(&path, b"not an MP4").unwrap();
    let player = Player::new(path.clone(), Default::default(), None).unwrap();
    assert!(!player.request.sound);
    let start = Instant::now();
    while player.state.lock().unwrap().error.is_none() {
        assert!(start.elapsed() < Duration::from_secs(4));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(fs::read(path).unwrap(), b"not an MP4");
}

pub(super) fn reach(p: &Player, ready: impl Fn(&Screen) -> bool) -> Screen {
    let start = Instant::now();
    loop {
        let view = p.state.lock().unwrap().clone();
        assert!(
            view.error.is_none(),
            "review at {}: {:?}",
            p.request.at,
            view.error
        );
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "stalled at {} of {}",
            view.at,
            view.duration
        );
        if ready(&view) {
            return view;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
#[cfg(windows)]
pub(in crate::history) fn muted_window(panel: &Panel) -> serde_json::Value {
    let player = panel.player.as_ref().unwrap();
    assert!(player.request.inspect && player.request.paused && !player.request.sound);
    assert_eq!(player.request.generation, 1);
    let screen = reach(player, |s| s.window.is_some());
    let w = screen.window.unwrap();
    assert!(!w.frames.is_empty() && !w.peaks.is_empty());
    assert_eq!(w.end, w.duration);
    assert!(w.start <= screen.at && screen.at < w.end);
    json!({"center_48k":screen.at,"start_48k":w.start,"end_48k":w.end,"frames":w.frames.len(),
        "peak_bins":w.peaks.len(),"paused":true,"muted":true})
}

pub(crate) fn playback(path: &Path, still_dir: Option<&Path>) -> serde_json::Value {
    let ctx = egui::Context::default();
    let mut player = Player::new(path.to_owned(), ctx.clone(), None).unwrap();
    let first = reach(&player, |s| s.at >= SECOND / 2 && s.image.is_some());
    let duration = first.duration;
    assert!(duration > 6 * SECOND);
    let image = first.image.unwrap();
    assert!(image.width().max(image.height()) <= 720 && image.width().min(image.height()) >= 180);
    assert!(
        image
            .pixels()
            .any(|p| p[0] > 150 || p[1] > 150 || p[2] > 150)
    );
    let render = |p: &mut Player| {
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| p.show(ui, true));
        });
        assert!(p.texture.is_some());
    };
    render(&mut player);
    player.change(first.at, true, false);
    let held = reach(&player, |s| s.image.is_some());
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(player.state.lock().unwrap().at, held.at);
    let seek = 5 * SECOND + SECOND / 2;
    player.change(3 * SECOND, true, false);
    player.change(seek, true, false);
    let paused = reach(&player, |s| s.image.is_some());
    assert_eq!(paused.at, seek);
    assert_eq!(paused.generation, player.request.generation);
    render(&mut player);
    // Compare the seek with actual sequential decoding, not just the UI
    // time label. The test source is a moving 25 fps pattern.
    let mut sequential = Review::open(path, 0).unwrap();
    let mut reference = None;
    while let Some(block) = sequential.read().unwrap() {
        if block.start > seek {
            break;
        }
        reference = block.image;
    }
    let reference = reference.unwrap();
    let shown = paused.image.unwrap();
    assert_eq!(shown.dimensions(), reference.dimensions());
    let error = reference
        .as_raw()
        .iter()
        .zip(shown.as_raw())
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum::<u64>() as f64
        / reference.as_raw().len() as f64;
    assert!(error < 3.0, "seeked picture differs by {error}");
    drop(sequential);
    let alignment = super::alignment::tests::review_reference(&ctx, &mut player, still_dir);
    let native = std::env::var("ORANGE_TEST_SILENT_CLOCK").as_deref() == Ok("1");
    player.gain.store(0, Ordering::Release);
    player.change(SECOND, false, native);
    // Require a new pulse after the initial seek and the entire peak window.
    let sample = reach(&player, |s| s.at > SECOND + SECOND / 2 && s.peak > 100);
    assert!(
        sample.at < 5 * SECOND,
        "first new peak {} at {}",
        sample.peak,
        sample.at
    );
    let end = reach(&player, |s| s.ended);
    assert_eq!(end.at, duration);
    player.change(0, false, false);
    let replay = reach(&player, |s| s.at >= STEP && s.image.is_some());
    assert!(!replay.ended && replay.at < SECOND);
    let state = player.state.clone();
    drop(player);
    let start = Instant::now();
    while Arc::strong_count(&state) > 1 {
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(10));
    }
    json!({"width":image.width(),"height":image.height(),"duration_48k":duration,"paused_48k":held.at,
        "seek_48k":paused.at,"seek_mean_absolute_error":error,"restarted_48k":replay.at,"decoded_peak":sample.peak,"output_gain":0,
        "native_device_clock":native,"alignment":alignment,"released":true})
}

#[test]
#[ignore = "Requires ORANGE_TEST_REPLAY_DIR from the disposable instant replay test"]
fn reopen_saved_replay_from_archive_and_seek_past_the_first_split() {
    use crate::history::instant::Archive;
    let dir = PathBuf::from(std::env::var_os("ORANGE_TEST_REPLAY_DIR").unwrap());
    let id = "c0a0000000001234567890abcdef1234";
    for name in ["landscape", "portrait"] {
        let root = dir.join(name).join(if cfg!(target_os = "macos") {
            "Library/Application Support/Orange Streaming"
        } else {
            "Orange Streaming"
        });
        let record = orange_sessions::record(&root, 1, id).unwrap();
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut archive = Archive::default();
        let mut panel = Panel::default();
        let mut draw = |events| {
            ctx.run(
                egui::RawInput {
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        archive.show(ui, id, &record.saved_clips, true, &mut panel)
                    });
                },
            )
        };
        draw(vec![]);
        let buttons = draw(vec![])
            .shapes
            .into_iter()
            .filter_map(|it| {
                if let egui::Shape::Text(t) = it.shape
                    && t.galley.job.text == "回放录像"
                {
                    Some(t.visual_bounding_rect().center())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(buttons.len(), 2);
        let pos = buttons[1];
        for pressed in [true, false] {
            draw(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                },
            ]);
        }
        let p = panel.player.as_mut().unwrap();
        let clip = &record.saved_clips[1];
        assert_eq!(p.path, Path::new(&clip.path));
        let start = reach(p, |s| s.image.is_some() && s.at > SECOND / 5);
        assert_eq!(
            start.image.as_ref().unwrap().height() > start.image.as_ref().unwrap().width(),
            name == "portrait"
        );
        p.change(3 * SECOND, true, false);
        let paused = reach(p, |s| s.image.is_some());
        assert_eq!(paused.at, 3 * SECOND);
        assert!(!p.request.sound && p.request.paused);
        let edit =
            orange_program::recording::recovery::clip::prepare(&p.path, 0..3500, || false).unwrap();
        assert!(edit.summary().frames > 70);
        eprintln!(
            "Replay archive evidence {}",
            json!({"canvas":name,"clip":clip.number,"duration_48k":start.duration,
            "paused_at_48k":paused.at,"muted":true,"highlight_frames":edit.summary().frames})
        );
    }
}

#[test]
#[ignore = "local MP4 test recording supplied via ORANGE_TEST_REVIEW_FILE"]
fn review_existing_test_clip() {
    let path = PathBuf::from(std::env::var_os("ORANGE_TEST_REVIEW_FILE").unwrap());
    println!("{}", playback(&path, None));
}

#[test]
fn live_output_pauses_sound_and_closing_archive_cancels_review() {
    let (commands, rx) = mpsc::channel();
    let state = Arc::new(Mutex::new(Screen {
        generation: 1,
        at: SECOND,
        duration: 5 * SECOND,
        ..Default::default()
    }));
    let player = Player {
        path: "sample.mp4".into(),
        commands,
        state: state.clone(),
        gain: Arc::new(AtomicU8::new(20)),
        request: Request {
            at: 0,
            inspect: false,
            paused: false,
            sound: true,
            generation: 1,
        },
        texture: None,
        drag: None,
        alignment: Default::default(),
        highlight: Default::default(),
    };
    let ctx = egui::Context::default();
    let mut archive = super::super::Archive::new(Path::new("unused"), 1);
    archive.history.review.player = Some(player);
    let _ = ctx.run(Default::default(), |ctx| {
        archive.history.playback(ctx, true)
    });
    let next = rx.try_recv().unwrap();
    assert!(next.paused && !next.sound);
    assert_eq!(next.at, SECOND);
    assert_eq!(next.generation, 2);
    archive.show(&ctx, false);
    assert!(archive.history.review.player.is_none());
    assert_eq!(state.lock().unwrap().generation, u64::MAX);
    assert!(rx.try_recv().is_err());
}

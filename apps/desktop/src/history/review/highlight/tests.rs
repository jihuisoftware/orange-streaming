use super::super::{Player, SECOND, tests::reach};
use super::*;
use egui::{Context, Event, RawInput};
use std::time::Instant;

fn view(ctx: &Context, player: &mut Player, events: Vec<Event>) -> egui::FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(550., 990.),
            )),
            focused: true,
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| player.show(ui, false));
        },
    )
}
fn press(ctx: &Context, player: &mut Player, label: &str) {
    view(ctx, player, vec![]);
    let pos = view(ctx, player, vec![])
        .shapes
        .into_iter()
        .find_map(|item| {
            if let egui::Shape::Text(text) = item.shape
                && text.galley.job.text == label
            {
                let bounds = text.visual_bounding_rect().intersect(item.clip_rect);
                if bounds.is_positive() {
                    return Some(bounds.center());
                }
            }
            None
        })
        .unwrap_or_else(|| panic!("missing {label}"));
    for pressed in [true, false] {
        view(
            ctx,
            player,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                },
            ],
        );
    }
}
fn settle(panel: &mut Panel) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while panel.pending.is_some() {
        panel.poll();
        assert!(Instant::now() < deadline, "clip task timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn closing_the_panel_requests_cancellation_and_never_promotes_a_late_result() {
    let mut panel = Panel::default();
    let (tx, rx) = mpsc::channel();
    panel.spawn(&Context::default(), false, move |signal| {
        while !signal.cancelled() {
            std::thread::sleep(Duration::from_millis(5));
        }
        tx.send(()).unwrap();
        Err(io::ErrorKind::Interrupted.into())
    });
    drop(panel);
    rx.recv_timeout(Duration::from_secs(3)).unwrap();
}

#[test]
fn a_replacement_file_invalidates_the_pending_range() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("local.mp4");
    std::fs::write(&path, b"first").unwrap();
    let mut panel = Panel::default();
    panel.change(50..2000, Revision::read(&path).unwrap());
    std::fs::write(&path, b"replacement").unwrap();
    let frame = Screen {
        at: 0,
        duration: 3 * SECOND,
        revision: Revision::read(&path).ok(),
        ..Default::default()
    };
    let _ = Context::default().run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            panel.show(
                ui,
                &path,
                &frame,
                super::super::View::Archive { allow_sound: false },
            );
        });
    });
    assert!(panel.range.is_none() && panel.pending.is_none() && panel.prepared.is_none());
}

#[test]
#[ignore = "Requires ORANGE_TEST_BOOKMARK_DIR from the disposable recording bookmark fixture"]
fn archive_marks_open_the_correct_recording_and_build_a_muted_selection() {
    use crate::history::{marks::Archive, review};
    let root = PathBuf::from(std::env::var_os("ORANGE_TEST_BOOKMARK_DIR").unwrap())
        .join("bookmark-fixture");
    let profile = root.join(if cfg!(target_os = "macos") {
        "Library/Application Support/Orange Streaming"
    } else {
        "Orange Streaming"
    });
    let id = "aaaabbbbccccdddd1111222233334444";
    let record = orange_sessions::record(&profile, 1, id).unwrap();
    assert_eq!(record.recording_marks.len(), 4);
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut archive = Archive::default();
    let mut review = review::Panel::default();
    let mut samples = vec![];
    for m in &record.recording_marks {
        let mut draw = |events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1050., 990.),
                    )),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| archive.show(ui, id, &record, true, &mut review));
                },
            )
        };
        let mut click = |label: &str| {
            draw(vec![]);
            let pos = draw(vec![])
                .shapes
                .into_iter()
                .find_map(|it| {
                    if let egui::Shape::Text(t) = it.shape
                        && t.galley.job.text == label
                    {
                        return Some(t.visual_bounding_rect().center());
                    }
                    None
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            for pressed in [true, false] {
                draw(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
        };
        click(m.category.label());
        let remuxed = m.path.ends_with(".flv");
        click(if remuxed {
            "定位副本 1"
        } else {
            "定位并选取片段"
        });
        let p = review.player.as_mut().unwrap();
        let frame = reach(p, |f| f.image.is_some());
        assert!(p.request.paused && !p.request.sound);
        assert_eq!(frame.at, m.at_ms * 48);
        let path = if remuxed {
            &record.copies[0].path
        } else {
            &m.path
        };
        assert_eq!(p.path, Path::new(path));
        view(&ctx, p, vec![]);
        let focus = p.highlight.focus.unwrap();
        assert_eq!(focus.number, m.number);
        let range = p.highlight.range.clone().unwrap();
        assert!(range.contains(&m.at_ms));
        assert_eq!(range.end, frame.duration.div_ceil(48));
        press(&ctx, p, "检查可导出范围");
        settle(&mut p.highlight);
        let info = p
            .highlight
            .prepared
            .as_ref()
            .unwrap_or_else(|| panic!("{}", p.highlight.note))
            .summary();
        assert!((info.start_90k..info.end_90k).contains(&(m.at_ms * 90)));
        let dest = root.join(format!("bookmark-{}.mp4", m.number));
        p.highlight.export(&ctx, dest.clone());
        settle(&mut p.highlight);
        assert_eq!(
            p.highlight.saved.as_ref(),
            Some(&dest),
            "{}",
            p.highlight.note
        );
        let mut decoded = orange_capture::player::Review::open(&dest, m.at_ms * 48).unwrap();
        assert!(decoded.read().unwrap().unwrap().image.is_some());
        samples.push(
            serde_json::json!({"number":m.number,"source_ms":m.at_ms,"paused_at_48k":frame.at,
            "range_ms":[range.start,range.end],"actual_90k":[info.start_90k,info.end_90k],
            "copy":remuxed,"muted":true,"decoded_at_mark":true}),
        );
    }
    eprintln!(
        "Bookmark review {}",
        serde_json::json!({"cases":samples,"filter_and_seek":true})
    );
}

#[test]
#[ignore = "Uses temporary Orange MP4s generated by the packaged highlight integration test"]
fn export_from_review_marks_and_reopen_in_the_native_player() {
    let dir = PathBuf::from(std::env::var_os("ORANGE_TEST_HIGHLIGHT_DIR").unwrap());
    for label in ["wide", "tall", "remux"] {
        let path = dir.join(format!("{label}.mp4"));
        let dest = dir.join(format!("{label}-local.mp4"));
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut player = Player::new(path.clone(), ctx.clone(), None).unwrap();
        let paused = |p: &Player| reach(p, |view| view.image.is_some());
        player.change(SECOND / 2, true, false);
        let first = paused(&player);
        assert!(first.duration >= 6 * SECOND);
        press(&ctx, &mut player, "导出高光片段…");
        paused(&player);
        assert!(player.request.paused && !player.request.sound);
        player.change(SECOND * 5 + SECOND / 2, true, false);
        paused(&player);
        press(&ctx, &mut player, "当前设为终点");
        assert_eq!(player.highlight.range, Some(500..5500));
        press(&ctx, &mut player, "检查可导出范围");
        settle(&mut player.highlight);
        let get = |p: &Player| {
            p.highlight
                .prepared
                .as_ref()
                .unwrap_or_else(|| panic!("{}", p.highlight.note))
                .summary()
        };
        let planned = get(&player);
        assert!(planned.start_90k > 45000 && planned.end_90k <= 495000);
        press(&ctx, &mut player, "定位实际起点");
        let aligned = paused(&player);
        assert!(aligned.at.abs_diff((planned.start_90k * 48).div_ceil(90)) <= 1);
        press(&ctx, &mut player, "静音试看选段");
        assert!(player.highlight.previewing() && !player.request.sound && !player.request.paused);
        let until = Instant::now() + Duration::from_secs(12);
        while player.highlight.previewing() {
            view(&ctx, &mut player, vec![]);
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(15));
        }
        let last = paused(&player);
        assert!(player.request.paused && !player.request.sound);
        assert_eq!(last.at, (planned.last_picture_90k * 48).div_ceil(90));
        assert!(!dest.exists());
        press(&ctx, &mut player, "前移到上个关键帧");
        paused(&player);
        assert!(player.highlight.prepared.is_none());
        assert_eq!(player.highlight.range, Some(0..5500));
        press(&ctx, &mut player, "检查可导出范围");
        settle(&mut player.highlight);
        let saved = get(&player);
        assert_eq!(saved.start_90k, 0);
        // Inject the user's destination at the file picker boundary.
        player.highlight.export(&ctx, dest.clone());
        settle(&mut player.highlight);
        assert_eq!(
            player.highlight.saved.as_ref(),
            Some(&dest),
            "{}",
            player.highlight.note
        );
        press(&ctx, &mut player, "回放新片段");
        let output = player.highlight.replay.take().unwrap();
        assert_eq!(output, dest);
        press(&ctx, &mut player, "导出静音副本");
        assert!(player.highlight.silent && player.highlight.saved.is_none());
        press(&ctx, &mut player, "检查可导出范围");
        settle(&mut player.highlight);
        let muted = dir.join(format!("{label}-silent.mp4"));
        player.highlight.export(&ctx, muted.clone());
        settle(&mut player.highlight);
        assert_eq!(
            player.highlight.saved.as_ref(),
            Some(&muted),
            "{}",
            player.highlight.note
        );
        let silent_player = Player::new(muted, ctx.clone(), None).unwrap();
        let silent_frame = reach(&silent_player, |s| s.at > SECOND / 2 && s.image.is_some());
        assert_eq!(silent_frame.peak, 0);
        drop(silent_player);
        drop(player);
        let mut replay = Player::new(output, ctx.clone(), None).unwrap();
        let start = reach(&replay, |s| s.at > SECOND / 4 && s.image.is_some());
        let image = start.image.unwrap();
        assert_eq!(image.height() > image.width(), label == "tall");
        replay.change(SECOND * 3, true, false);
        assert!(paused(&replay).image.is_some());
        assert!(!replay.request.sound);
        eprintln!(
            "Clip review {}",
            serde_json::json!({"case":label,"planned":planned,"saved":saved,"duration_48k":start.duration,"first_frame_size":[image.width(),image.height()],"preview_stop_48k":last.at,"reopened_and_sought":true,"sound":false,"silent_export_peak":silent_frame.peak})
        );
    }
}

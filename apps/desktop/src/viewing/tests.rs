use super::*;

#[test]
fn programme_picture_fits_a_narrow_viewport_after_wider_controls() {
    let ctx = egui::Context::default();
    let tex = ctx.load_texture(
        "layout-check",
        egui::ColorImage::filled([320, 180], egui::Color32::GRAY),
        egui::TextureOptions::LINEAR,
    );
    ctx.set_pixels_per_point(2.);
    let mut painted = egui::Rect::NOTHING;
    for _ in 0..3 {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(265., 700.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.allocate_space(egui::vec2(480., 12.));
                    painted = programme_texture(ui, &tex).rect;
                });
            },
        );
    }
    assert!(
        painted.is_positive() && painted.right() <= 265. && painted.width() < 320.,
        "{painted:?}"
    );
    assert!((painted.width() / painted.height() - 16. / 9.).abs() < 0.02);
}

#[test]
fn programme_thumbnails_require_the_requested_canvas_and_bounded_jpeg() {
    use orange_program::canvas::Canvas;
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut bytes)
        .encode(
            &vec![42; 180 * 320 * 3],
            180,
            320,
            image::ExtendedColorType::Rgb8,
        )
        .unwrap();
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    assert_eq!(
        thumbnail(&encoded, Canvas::Portrait).unwrap().size,
        [180, 320]
    );
    assert!(thumbnail(&encoded, Canvas::Landscape).is_none());
    assert!(thumbnail("broken", Canvas::Portrait).is_none());
    assert!(thumbnail(&"A".repeat(65537), Canvas::Portrait).is_none());
}
fn click(ctx: &egui::Context, form: &mut Editor, connection: i64, label: &str) -> Option<Check> {
    click_with_offer(ctx, form, connection, label, None).map(|(check, _)| check)
}
fn click_with_offer(
    ctx: &egui::Context,
    form: &mut Editor,
    connection: i64,
    label: &str,
    offer: Option<Offer>,
) -> Option<(Check, Option<Recognition>)> {
    let mut saved = None;
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 650.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(check) = form.show_with_recovery(
                        ui,
                        "one-show",
                        "main",
                        connection,
                        std::iter::empty(),
                        offer,
                    ) {
                        saved = Some(check);
                    }
                });
            },
        )
    };
    draw(vec![]);
    let shapes = draw(vec![]).shapes;
    let point = shapes
        .iter()
        .find_map(|s| {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.job.text == label
            {
                Some(t.visual_bounding_rect().center())
            } else {
                None
            }
        })
        .expect("visible observation control");
    let event = |pressed| egui::Event::PointerButton {
        pos: point,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    draw(vec![egui::Event::PointerMoved(point), event(true)]);
    draw(vec![event(false)]);
    saved
}
#[test]
fn observation_requires_explicit_sound_picture_receiver_and_current_connection() {
    let ctx = egui::Context::default();
    let mut form = Editor::default();
    click(&ctx, &mut form, 1, "记录实际观看结果");
    click(&ctx, &mut form, 1, "受控接收端");
    click(&ctx, &mut form, 1, "看到画面");
    assert!(click(&ctx, &mut form, 1, "保存本次观察").is_none());
    click(&ctx, &mut form, 2, "记录实际观看结果");
    click(&ctx, &mut form, 2, "平台观看端");
    click(&ctx, &mut form, 2, "没有画面");
    click(&ctx, &mut form, 2, "听到声音");
    let saved = click(&ctx, &mut form, 2, "保存本次观察").unwrap();
    assert!(saved.valid());
    assert_eq!(saved.connection, 2);
    assert_eq!(saved.receiver, Receiver::PlatformPlayer);
    assert!(!saved.picture && saved.sound);
}
#[test]
fn recovery_needs_a_fresh_positive_identification_at_the_same_receiver() {
    use orange_program::team::recovery::Picture;
    let ctx = egui::Context::default();
    let offer = |revision| {
        Some(Offer {
            loopback: true,
            audio_recent: Some(false),
            connection: 4,
            expected: Recognition {
                picture: Picture::Backup,
                revision: Some(revision),
            },
        })
    };
    for change in ["none", "revision", "receiver", "picture", "positive"] {
        let mut form = Editor::default();
        let mut press =
            |button, revision| click_with_offer(&ctx, &mut form, 4, button, offer(revision));
        for button in ["记录实际观看结果", "受控接收端", "看到画面", "没有声音"]
        {
            press(button, 1);
        }
        if change != "none" {
            press("我在观看端辨认出本代接管后的备用场景", 1);
        }
        if change == "receiver" {
            press("平台观看端", 1);
            press("受控接收端", 1);
        }
        if change == "picture" {
            press("没有画面", 1);
            press("看到画面", 1);
        }
        let (check, recognition) =
            press("保存本次观察", if change == "revision" { 2 } else { 1 }).unwrap();
        assert!(check.picture && !check.sound);
        assert_eq!(
            recognition,
            (change == "positive").then_some(offer(1).unwrap().expected)
        );
    }
}
#[test]
fn stale_audio_clears_a_mark_without_changing_the_observed_result() {
    let ctx = egui::Context::default();
    let expected = Recognition {
        picture: orange_program::team::recovery::Picture::Presenter,
        revision: None,
    };
    for (initial, audio, accepted) in [
        (Some(true), Some(true), true),
        (None, None, true),
        (Some(true), None, false),
        (Some(true), Some(false), false),
    ] {
        let mut form = Editor::default();
        let mut press = |button, audio_recent| {
            click_with_offer(
                &ctx,
                &mut form,
                4,
                button,
                Some(Offer {
                    loopback: false,
                    connection: 4,
                    expected,
                    audio_recent,
                }),
            )
        };
        for button in [
            "记录实际观看结果",
            "平台观看端",
            "看到画面",
            "听到声音",
            "我在观看端辨认出本代接管后的主持画面",
        ] {
            press(button, initial);
        }
        let (check, mark) = press("保存本次观察", audio).unwrap();
        assert!(check.picture && check.sound);
        assert_eq!(mark, accepted.then_some(expected));
    }
}

#[test]
fn evidence_hashes_only_finished_nonempty_files_and_honors_cancellation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("evidence.mp4");
    std::fs::write(&path, []).unwrap();
    let stop = AtomicBool::new(false);
    assert!(digest_file(&path, &stop).is_err());
    std::fs::write(&path, b"abc").unwrap();
    assert_eq!(
        digest_file(&path, &stop).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    stop.store(true, Ordering::Release);
    assert!(digest_file(&path, &stop).is_err());
}

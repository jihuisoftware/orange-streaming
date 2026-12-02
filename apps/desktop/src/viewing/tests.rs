use super::*;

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
                    if let Some(check) =
                        form.show(ui, "one-show", "main", connection, std::iter::empty())
                    {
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

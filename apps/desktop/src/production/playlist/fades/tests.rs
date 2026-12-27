use super::*;

#[test]
fn playlist_fade_editor_preserves_unselected_buses_and_supports_clearing() {
    let ctx = egui::Context::default();
    let mut spec = None;
    let press = |spec: &mut Option<Spec>, label: &str| {
        let mut paint = |events| {
            ctx.run(
                egui::RawInput {
                    focused: true,
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(580., 600.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| row(ui, spec));
                },
            )
        };
        paint(vec![]);
        let pos = paint(vec![])
            .shapes
            .into_iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = s.shape
                    && t.galley.job.text == label
                {
                    return Some(t.visual_bounding_rect().center());
                }
                None
            })
            .unwrap_or_else(|| panic!("missing {label}"));
        for pressed in [true, false] {
            paint(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                },
            ]);
        }
    };
    press(&mut spec, "切入时调整素材音量");
    assert!(!spec.unwrap().valid());
    press(&mut spec, "录像目标");
    press(&mut spec, "25%");
    press(&mut spec, "立即切换音量");
    assert_eq!(spec.unwrap().targets.lanes(), [None, Some(25), None]);
    assert_eq!(spec.unwrap().fade_ms, 0);
    press(&mut spec, "还原三路音量");
    assert_eq!(spec.unwrap().targets.lanes(), [Some(100); 3]);
    press(&mut spec, "切入时调整素材音量");
    assert!(spec.is_none());
}

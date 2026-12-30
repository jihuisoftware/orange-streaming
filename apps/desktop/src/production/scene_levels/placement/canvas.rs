use super::{Canvas, Diagram, Goal, Rect, View, egui};
use orange_program::scene::SCALE;

fn inset(right: bool, bottom: bool) -> Rect {
    Rect {
        x: if right { 650 } else { 50 },
        y: if bottom { 650 } else { 50 },
        w: 300,
        h: 300,
    }
}

pub(super) fn edit(
    ui: &mut egui::Ui,
    view: &View,
    goal: Goal,
    others: &[Rect],
    diagram: &mut Diagram,
) -> Option<Goal> {
    if view.animated {
        ui.weak("固定位置后仍按原时间播放透明度动效。选择「跟随原布局」可回到正在播放的位置。");
    }
    if view.overlay {
        ui.weak("此层不进入净画面录像。");
    }
    if view.remaining_ms > 0 {
        ui.label(format!("移动中 · 剩余 {} ms", view.remaining_ms));
    }
    let mut bounds = goal.bounds(view.authored);
    let mut next = diagram
        .show(
            ui,
            view.canvas == Canvas::Portrait,
            view.current,
            bounds,
            others,
        )
        .map(|bounds| Goal::Fixed { bounds });
    ui.horizontal_wrapped(|ui| {
        for (label, right, bottom) in [
            ("左上角", false, false),
            ("右上角", true, false),
            ("左下角", false, true),
            ("右下角", true, true),
        ] {
            if ui
                .small_button(label)
                .on_hover_text("宽高各为画布的 30%，距边缘 5%")
                .clicked()
            {
                next = Some(Goal::Fixed {
                    bounds: inset(right, bottom),
                });
            }
        }
        if ui.small_button("全画布").clicked() {
            next = Some(Goal::Fixed { bounds: Rect::FULL });
        }
        if ui.small_button("跟随原布局").clicked() {
            next = Some(Goal::Authored {});
        }
    });
    let before = bounds;
    ui.horizontal_wrapped(|ui| {
        ui.label("千分比");
        // Allow a full-frame source to shrink before moving it.
        ui.add(
            egui::DragValue::new(&mut bounds.w)
                .range(10..=SCALE)
                .prefix("宽 "),
        );
        ui.add(
            egui::DragValue::new(&mut bounds.h)
                .range(10..=SCALE)
                .prefix("高 "),
        );
        bounds.x = bounds.x.min(SCALE - bounds.w);
        bounds.y = bounds.y.min(SCALE - bounds.h);
        ui.add(
            egui::DragValue::new(&mut bounds.x)
                .range(0..=SCALE - bounds.w)
                .prefix("左 "),
        );
        ui.add(
            egui::DragValue::new(&mut bounds.y)
                .range(0..=SCALE - bounds.h)
                .prefix("上 "),
        );
    });
    if bounds != before {
        next = Some(Goal::Fixed { bounds });
    }
    next
}

/// Show both targets at the same scale, without opening a preview feed.
pub(super) fn review(ui: &mut egui::Ui, status: &super::Status, review: &super::Edit) {
    let height = (ui.available_width() / 2.55).clamp(70., 146.);
    ui.horizontal_wrapped(|ui| {
        for canvas in super::CANVASES {
            if !review.changes.iter().any(|c| c.canvas == canvas)
                && !review.levels.iter().any(|c| c.value(canvas).is_some())
            {
                continue;
            }
            let size = match canvas {
                Canvas::Landscape => egui::vec2(height * 16. / 9., height),
                Canvas::Portrait => egui::vec2(height * 9. / 16., height),
            };
            let (frame, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let p = ui.painter_at(frame);
            p.rect_filled(frame, 3., egui::Color32::from_rgb(23, 30, 40));
            for v in status.views.iter().rev().filter(|v| v.canvas == canvas) {
                let target = review
                    .changes
                    .iter()
                    .find(|c| c.layer == v.layer && c.canvas == canvas);
                let b = target.map_or(v.current, |c| c.goal.bounds(v.authored));
                let min = frame.min
                    + egui::vec2(size.x * f32::from(b.x), size.y * f32::from(b.y)) / 1000.;
                let rect = egui::Rect::from_min_size(
                    min,
                    egui::vec2(size.x * f32::from(b.w), size.y * f32::from(b.h)) / 1000.,
                );
                let fade = review
                    .levels
                    .iter()
                    .find(|c| c.layer == v.layer)
                    .and_then(|c| c.value(canvas));
                let highlight = target.is_some() || fade.is_some();
                let color = if fade == Some(0) {
                    egui::Color32::from_rgb(241, 108, 87)
                } else if highlight {
                    egui::Color32::from_rgb(255, 169, 54)
                } else {
                    egui::Color32::GRAY
                };
                p.rect_stroke(rect, 0., (1.5, color), egui::StrokeKind::Inside);
                if highlight {
                    p.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        fade.map_or_else(
                            || format!("#{}", v.layer),
                            |n| format!("#{} · {n}%", v.layer),
                        ),
                        egui::FontId::monospace(12.),
                        color,
                    );
                }
            }
        }
    });
    egui::ScrollArea::vertical()
        .id_salt("placement-review")
        .max_height(148.)
        .show(ui, |ui| {
            for change in &review.levels {
                ui.strong(format!("强度 · {}", change.description()));
            }
            for change in &review.changes {
                if let Some(v) = status
                    .views
                    .iter()
                    .find(|v| v.layer == change.layer && v.canvas == change.canvas)
                {
                    ui.label(format!("{} {}", v.source.label(), change.description()));
                }
            }
        });
}

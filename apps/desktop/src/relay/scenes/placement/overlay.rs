//! All marks go to the editor painter, outside both compositor textures.
use super::{
    Rect, SCALE,
    geometry::{Edge, Edge::*, Grip, HANDLES, Placement, frame},
};
use eframe::egui::{self, Color32, CursorIcon, Painter, Pos2, StrokeKind};

const ACCENT: Color32 = Color32::from_rgb(255, 169, 54);
const GUIDE: Color32 = Color32::from_rgb(97, 235, 245);
const INK: Color32 = Color32::from_rgb(17, 29, 42);

fn point(area: egui::Rect, x: u16, y: u16) -> Pos2 {
    area.min + egui::vec2(area.width() * f32::from(x), area.height() * f32::from(y)) / SCALE as f32
}
pub(super) fn screen(area: egui::Rect, b: Rect) -> egui::Rect {
    egui::Rect::from_min_max(point(area, b.x, b.y), point(area, b.x + b.w, b.y + b.h))
}
fn handle(rect: egui::Rect, grip: Grip) -> Option<Pos2> {
    if (grip.0 == Middle && rect.width() < 26.) || (grip.1 == Middle && rect.height() < 26.) {
        return None;
    }
    let axis = |a: f32, b: f32, e: Edge| match e {
        Start => a,
        Middle => (a + b) * 0.5,
        End => b,
    };
    Some(egui::pos2(
        axis(rect.left(), rect.right(), grip.0),
        axis(rect.top(), rect.bottom(), grip.1),
    ))
}
pub(super) fn hit(rect: egui::Rect, pos: Pos2) -> Option<Grip> {
    // Leave the middle draggable even for the smallest legal layers.
    if (pos.x - rect.center().x).abs() < rect.width() * 0.24
        && (pos.y - rect.center().y).abs() < rect.height() * 0.24
    {
        return None;
    }
    HANDLES
        .into_iter()
        .filter_map(|g| {
            let distance = handle(rect, g)?.distance_sq(pos);
            (distance <= 49.).then_some((g, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(g, _)| g)
}
pub(super) fn cursor(grip: Grip) -> CursorIcon {
    match grip {
        Grip(Middle, Middle) => CursorIcon::Grabbing,
        Grip(Middle, _) => CursorIcon::ResizeVertical,
        Grip(_, Middle) => CursorIcon::ResizeHorizontal,
        Grip(Start, Start) | Grip(End, End) => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}
pub(super) fn margin(p: &Painter, area: egui::Rect, inset: u16) {
    let safe = screen(area, frame(inset));
    p.rect_stroke(
        safe,
        0.,
        (2., Color32::from_black_alpha(120)),
        StrokeKind::Middle,
    );
    p.rect_stroke(
        safe,
        0.,
        (1., Color32::from_white_alpha(193)),
        StrokeKind::Middle,
    );
}
pub(super) fn outline(p: &Painter, rect: egui::Rect, editable: bool) {
    let colour = if editable {
        ACCENT
    } else {
        Color32::LIGHT_GRAY
    };
    p.rect_stroke(rect, 0., (1.5, colour), StrokeKind::Inside);
    if editable {
        for g in HANDLES {
            if let Some(pos) = handle(rect, g) {
                let size = (rect.width().min(rect.height()) * 0.33).clamp(3., 8.);
                let square = egui::Rect::from_center_size(pos, egui::Vec2::splat(size));
                p.rect_filled(square, 1., ACCENT);
                p.rect_stroke(square, 1., (1., INK), StrokeKind::Inside);
            }
        }
    }
}
pub(super) fn readout(p: &Painter, area: egui::Rect, placement: Placement) {
    let line = |points| {
        p.line_segment(points, (2.5, Color32::from_black_alpha(170)));
        p.line_segment(points, (1., GUIDE));
    };
    if let Some(x) = placement.guides[0] {
        line([point(area, x, 0), point(area, x, SCALE)]);
    }
    if let Some(y) = placement.guides[1] {
        line([point(area, 0, y), point(area, SCALE, y)]);
    }
    let b = placement.bounds;
    let label = format!("X {}  Y {}   {} × {} ‰", b.x, b.y, b.w, b.h);
    let text = p.layout_no_wrap(label, egui::FontId::monospace(12.), Color32::WHITE);
    let pos = area.left_top() + egui::vec2(7., 7.);
    p.rect_filled(
        egui::Rect::from_min_size(pos, text.size()).expand(4.),
        4.,
        INK,
    );
    p.galley(pos, text, Color32::WHITE);
}

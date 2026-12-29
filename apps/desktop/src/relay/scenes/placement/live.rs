//! An isolated live-placement sketch. Share the canvas editor's grip,
//! snap and aspect solver without taking ownership of an editable scene.
use super::{
    Rect, egui,
    geometry::{self, Grip, MOVE},
    overlay,
};
use egui::{Color32, PointerButton, Pos2, Vec2};

struct Drag {
    origin: Rect,
    start: Pos2,
    size: Vec2,
    grip: Grip,
    targets: Vec<Rect>,
}
#[derive(Default)]
pub(crate) struct Diagram {
    drag: Option<Drag>,
}
fn grip(area: egui::Rect, pos: Pos2) -> Option<Grip> {
    overlay::hit(area, pos).or_else(|| area.contains(pos).then_some(MOVE))
}
impl Diagram {
    /// Return a new target only on release. A canvas resize, focus loss
    /// or Escape cancels the gesture and keeps the last staged rectangle.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        tall: bool,
        current: Rect,
        bounds: Rect,
        others: &[Rect],
    ) -> Option<Rect> {
        let width = ui
            .available_width()
            .clamp(72., if tall { 144. } else { 368. });
        let size = egui::vec2(
            width,
            if tall {
                width * 16. / 9.
            } else {
                width * 9. / 16.
            },
        );
        let (area, response) = ui.allocate_exact_size(size, egui::Sense::drag());
        let primary = PointerButton::Primary;
        let selection = overlay::screen(area, bounds);
        if response.drag_started_by(primary)
            && let Some(pos) = ui.input(|i| i.pointer.press_origin())
            && let Some(grip) = grip(selection, pos)
        {
            let mut targets = vec![Rect::FULL, geometry::frame(50)];
            targets.extend_from_slice(others);
            self.drag = Some(Drag {
                origin: bounds,
                start: pos,
                size,
                grip,
                targets,
            });
        }
        let mut result = None;
        let mut target = bounds;
        let mut guides = None;
        let released = response.drag_stopped_by(primary);
        if let Some(d) = self.drag.take()
            && d.size == size
            && ui.input(|i| i.focused && !i.key_pressed(egui::Key::Escape))
            && (released || response.dragged_by(primary))
            && let Some(pos) = response
                .interact_pointer_pos()
                .or_else(|| ui.input(|i| i.pointer.latest_pos()))
        {
            ui.ctx().set_cursor_icon(overlay::cursor(d.grip));
            let mods = ui.input(|i| i.modifiers);
            let placement = geometry::solve(
                d.origin,
                d.grip,
                pos - d.start,
                size,
                mods.shift,
                if mods.alt { &[] } else { &d.targets },
            );
            target = placement.bounds;
            if released {
                result = (target != d.origin).then_some(target);
            } else {
                guides = Some(placement);
                self.drag = Some(d);
            }
        } else if let Some(pos) = response.hover_pos()
            && let Some(g) = grip(selection, pos)
        {
            ui.ctx().set_cursor_icon(overlay::cursor(g));
        }
        let p = ui.painter_at(area);
        p.rect_filled(area, 3., Color32::from_rgb(23, 30, 40));
        overlay::margin(&p, area, 50);
        for &rect in others {
            p.rect_stroke(
                overlay::screen(area, rect),
                0.,
                (1., Color32::from_rgb(73, 87, 105)),
                egui::StrokeKind::Inside,
            );
        }
        overlay::outline(&p, overlay::screen(area, current), false);
        let box_rect = overlay::screen(area, target);
        p.rect_filled(
            box_rect,
            0.,
            Color32::from_rgba_unmultiplied(245, 140, 38, 45),
        );
        overlay::outline(&p, box_rect, true);
        if let Some(guides) = guides {
            overlay::readout(&p, area, guides);
        }
        result
    }
}

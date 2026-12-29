//! Positioning is a preview operation. During a drag the compositor sees a
//! temporary copy and a release commits at most one rectangle to the deck.
pub(super) mod arrange;
pub(crate) mod crop;
mod geometry;
pub(crate) mod live;
mod overlay;
#[cfg(test)]
pub(crate) mod tests;

use super::{Canvas, Layer, Rect, SCALE, Scene, motion::Timeline, music};
use eframe::egui;
use geometry::{Edge::*, Grip, MOVE, Placement};
use orange_program::scene::motion::Clock;

pub(super) struct Tools {
    snap: bool,
    margin: u16,
    drag: Option<Drag>,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            snap: true,
            margin: 0,
            drag: None,
        }
    }
}

struct Drag {
    scene: u32,
    layer: Layer,
    canvas: Canvas,
    time: u32,
    origin: Rect,
    screen: egui::Rect,
    start: egui::Pos2,
    grip: Grip,
    targets: Vec<Rect>,
    placement: Placement,
}

fn visible(layer: &Layer, canvas: Canvas) -> bool {
    !music(layer) && layer.layout(canvas).visible
}
fn displayed(layer: &Layer, canvas: Canvas, clock: Clock) -> Rect {
    let base = layer.layout(canvas).bounds;
    layer
        .motion
        .get(canvas)
        .map_or(base, |t| t.at(base, clock).0)
}
fn editable(layer: &Layer, canvas: Canvas, timeline: &Timeline) -> bool {
    visible(layer, canvas) && !layer.locked && timeline.edit_time(layer, canvas).is_some()
}

impl Tools {
    pub(super) fn active(&self) -> bool {
        self.drag.is_some()
    }
    pub(super) fn cancel(&mut self) {
        self.drag = None;
    }

    pub(super) fn controls(
        &mut self,
        ui: &mut egui::Ui,
        layer: Option<&mut Layer>,
        canvas: Canvas,
        timeline: &Timeline,
    ) -> bool {
        let mut changed = false;
        self.guides_ui(ui);
        let bounds = layer
            .filter(|l| editable(l, canvas, timeline))
            .and_then(|l| timeline.bounds_mut(l, canvas));
        ui.add_enabled_ui(bounds.is_some(), |ui| {
            ui.menu_button("对齐图层", |ui| {
                let Some(b) = bounds else { return };
                ui.weak(if self.margin == 0 {
                    "对齐画布"
                } else {
                    "对齐参考框，超出时限制在画布内"
                });
                let before = *b;
                for (label, x, y) in [
                    ("左对齐", Some(Start), None),
                    ("水平居中", Some(Middle), None),
                    ("右对齐", Some(End), None),
                    ("顶部对齐", None, Some(Start)),
                    ("垂直居中", None, Some(Middle)),
                    ("底部对齐", None, Some(End)),
                    ("画布居中", Some(Middle), Some(Middle)),
                ] {
                    if ui.button(label).clicked() {
                        geometry::align(b, self.margin, x, y);
                        ui.close();
                    }
                }
                if ui
                    .button(if self.margin == 0 {
                        "铺满画布"
                    } else {
                        "铺满参考框"
                    })
                    .clicked()
                {
                    *b = geometry::frame(self.margin);
                    ui.close();
                }
                changed = before != *b;
            })
            .response
            .on_disabled_hover_text("请选择未锁定的可见图层。带动效的图层需定位到起点或关键帧。");
        });
        ui.weak("操作提示").on_hover_text("拖动图层可移动，拖动边框控制点可缩放。按住 Shift 拖角保持比例，按 Esc 取消。松开后保存到当前画幅。");
        changed
    }

    fn guides_ui(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.snap, "吸附")
            .on_hover_text("靠近画布、参考框、其他可见图层的边或中心时吸附。按住 Alt 暂时关闭。");
        ui.menu_button(
            if self.margin == 0 {
                "参考框"
            } else if self.margin == 50 {
                "参考框 5%"
            } else {
                "参考框 10%"
            },
            |ui| {
                ui.weak("仅在草稿画布显示，各边向内留白");
                for (v, label) in [(0, "关闭参考框"), (50, "留白 5%"), (100, "留白 10%")] {
                    if ui.selectable_value(&mut self.margin, v, label).clicked() {
                        ui.close();
                    }
                }
            },
        );
    }

    fn targets(&self, scene: &Scene, id: u32, canvas: Canvas, clock: Clock) -> Vec<Rect> {
        self.excluding(scene, &[id], canvas, clock)
    }
    fn excluding(&self, scene: &Scene, ids: &[u32], canvas: Canvas, clock: Clock) -> Vec<Rect> {
        let mut targets = vec![Rect::FULL];
        if self.margin > 0 {
            targets.push(geometry::frame(self.margin));
        }
        for l in &scene.layers {
            if ids.contains(&l.id) || !visible(l, canvas) || l.layout(canvas).opacity == 0 {
                continue;
            }
            if let Some(t) = l.motion.get(canvas) {
                // A moving guide would change the target as the pointer rests.
                if matches!(clock, Clock::Running(_)) || t.at(l.layout(canvas).bounds, clock).1 == 0
                {
                    continue;
                }
            }
            targets.push(displayed(l, canvas, clock));
        }
        targets
    }

    pub(super) fn staged(
        &self,
        scene: &Scene,
        canvas: Canvas,
        timeline: &Timeline,
    ) -> Option<Scene> {
        let d = self.drag.as_ref()?;
        let mut copy = scene.clone();
        *d.destination(&mut copy, canvas, timeline)? = d.placement.bounds;
        Some(copy)
    }

    fn begin(
        &mut self,
        scene: &Scene,
        canvas: Canvas,
        timeline: &Timeline,
        selected: &mut Option<u32>,
        area: egui::Rect,
        pos: egui::Pos2,
    ) {
        let clock = timeline.clock();
        let screen = |l: &Layer| overlay::screen(area, displayed(l, canvas, clock));
        let handle = scene
            .layers
            .iter()
            .find(|l| Some(l.id) == *selected && editable(l, canvas, timeline))
            .and_then(|l| overlay::hit(screen(l), pos).map(|grip| (l, grip)));
        let Some((layer, grip)) = handle.or_else(|| {
            scene
                .layers
                .iter()
                .rev()
                .find(|l| visible(l, canvas) && screen(l).contains(pos))
                .map(|l| (l, MOVE))
        }) else {
            *selected = None;
            return;
        };
        *selected = Some(layer.id);
        if !editable(layer, canvas, timeline) {
            return;
        }
        let origin = displayed(layer, canvas, clock);
        self.drag = Some(Drag {
            scene: scene.id,
            canvas,
            layer: layer.clone(),
            time: timeline.edit_time(layer, canvas).unwrap(),
            origin,
            screen: area,
            start: pos,
            grip,
            targets: self.targets(scene, layer.id, canvas, clock),
            placement: Placement {
                bounds: origin,
                guides: [None, None],
            },
        });
    }

    pub(super) fn interact(
        &mut self,
        ui: &mut egui::Ui,
        res: &egui::Response,
        scene: &mut Scene,
        canvas: Canvas,
        timeline: &Timeline,
        selected: &mut Option<u32>,
    ) -> bool {
        let area = res.rect;
        let clock = timeline.clock();
        if res.clicked()
            && let Some(pos) = res.interact_pointer_pos()
        {
            *selected = scene
                .layers
                .iter()
                .rev()
                .find(|l| {
                    visible(l, canvas)
                        && overlay::screen(area, displayed(l, canvas, clock)).contains(pos)
                })
                .map(|l| l.id);
        }
        if res.drag_started_by(egui::PointerButton::Primary)
            && let Some(pos) = ui.input(|i| i.pointer.press_origin())
        {
            self.begin(scene, canvas, timeline, selected, area, pos);
        }
        let mut redraw = false;
        if let Some(mut d) = self.drag.take() {
            let released = res.drag_stopped_by(egui::PointerButton::Primary);
            let cancel = ui.input(|i| !i.focused || i.key_pressed(egui::Key::Escape));
            let pos = res
                .interact_pointer_pos()
                .or_else(|| ui.input(|i| i.pointer.latest_pos()));
            if !cancel
                && (res.dragged_by(egui::PointerButton::Primary) || released)
                && *selected == Some(d.layer.id)
                // Toolbars can reflow while the target layer changes. Only a
                // change of scale invalidates the gesture's screen deltas.
                && d.screen.size() == area.size()
                && let Some(pos) = pos
                && let Some(dest) = d.destination(scene, canvas, timeline)
            {
                let modifiers = ui.input(|i| i.modifiers);
                let targets = if self.snap && !modifiers.alt {
                    d.targets.as_slice()
                } else {
                    &[]
                };
                let result = geometry::solve(
                    d.origin,
                    d.grip,
                    pos - d.start,
                    area.size(),
                    modifiers.shift,
                    targets,
                );
                redraw = d.placement.bounds != result.bounds;
                if released {
                    *dest = result.bounds;
                } else {
                    d.placement = result;
                    self.drag = Some(d);
                }
            } else {
                redraw = true;
            }
        }
        let painter = ui.painter_at(area);
        if self.margin > 0 {
            overlay::margin(&painter, area, self.margin);
        }
        if let Some(l) = scene
            .layers
            .iter()
            .find(|l| Some(l.id) == *selected && visible(l, canvas))
        {
            let bounds = self
                .drag
                .as_ref()
                .map_or_else(|| displayed(l, canvas, clock), |d| d.placement.bounds);
            let rect = overlay::screen(area, bounds);
            let can_edit = editable(l, canvas, timeline);
            overlay::outline(&painter, rect, can_edit);
            if let Some(d) = &self.drag {
                ui.ctx().set_cursor_icon(overlay::cursor(d.grip));
                overlay::readout(&painter, area, d.placement);
            } else if can_edit
                && res.hovered()
                && let Some(pos) = res.hover_pos()
            {
                if let Some(grip) = overlay::hit(rect, pos) {
                    ui.ctx().set_cursor_icon(overlay::cursor(grip));
                } else if rect.contains(pos) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
            }
        }
        redraw
    }
}

impl Drag {
    fn destination<'a>(
        &self,
        scene: &'a mut Scene,
        canvas: Canvas,
        timeline: &Timeline,
    ) -> Option<&'a mut Rect> {
        if scene.id != self.scene || canvas != self.canvas {
            return None;
        }
        let layer = scene.layers.iter_mut().find(|l| **l == self.layer)?;
        if timeline.edit_time(layer, canvas) != Some(self.time) {
            return None;
        }
        timeline.bounds_mut(layer, canvas)
    }
}

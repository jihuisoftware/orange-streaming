//! A multi-layer edit is one private draft. No live command or change to
//! the saved scene is possible until the whole arrangement is accepted.
use super::super::layer_kind;
use super::{
    Canvas, Clock, Layer, Rect, SCALE, Scene, Timeline, Tools, displayed, egui,
    geometry::{self, Edge, Grip, MOVE, Placement},
    overlay, visible,
};
use math::{Axis, Member, envelope, transform};
mod math;
#[cfg(test)]
mod tests;

pub(in crate::relay::scenes) struct Group {
    source: Scene,
    draft: Scene,
    canvas: Canvas,
    time: u32,
    timeline: Timeline,
    ids: Vec<u32>,
    drag: Option<Drag>,
    note: Option<&'static str>,
}

struct Drag {
    members: Vec<Member>,
    original: Rect,
    screen: egui::Rect,
    grip: Grip,
    start: egui::Pos2,
    guides: Vec<Rect>,
    last: Placement,
}

fn eligible(layer: &Layer, canvas: Canvas, timeline: &Timeline) -> bool {
    let l = layer.layout(canvas);
    visible(layer, canvas)
        && l.opacity > 0
        && !layer.locked
        && timeline.edit_time(layer, canvas).is_some()
        && layer
            .motion
            .get(canvas)
            .is_none_or(|t| t.at(l.bounds, timeline.clock()).1 != 0)
}

impl Group {
    pub(in crate::relay::scenes) fn new(
        scene: &Scene,
        canvas: Canvas,
        clock: Clock,
        selected: Option<u32>,
    ) -> Self {
        let time = match clock {
            Clock::Inspect(at) => (at / 48) as u32,
            Clock::Running(_) => 0,
        };
        let mut timeline = Timeline::default();
        timeline.inspect(time);
        let ids = scene
            .layers
            .iter()
            .filter(|l| Some(l.id) == selected && eligible(l, canvas, &timeline))
            .map(|l| l.id)
            .collect();
        Self {
            source: scene.clone(),
            draft: scene.clone(),
            canvas,
            time,
            timeline,
            ids,
            drag: None,
            note: None,
        }
    }
    pub(in crate::relay::scenes) fn view(&self) -> &Scene {
        &self.draft
    }
    pub(in crate::relay::scenes) fn clock(&self) -> Clock {
        self.timeline.clock()
    }
    pub(in crate::relay::scenes) fn matches(&self, scene: &Scene, canvas: Canvas) -> bool {
        self.canvas == canvas && self.source == *scene
    }
    fn positions(&self) -> Vec<Member> {
        self.draft
            .layers
            .iter()
            .filter(|l| self.ids.contains(&l.id))
            .map(|l| Member {
                id: l.id,
                bounds: displayed(l, self.canvas, self.clock()),
            })
            .collect()
    }
    fn write(&mut self, items: &[Member]) -> bool {
        let mut draft = self.draft.clone();
        for item in items {
            let Some(layer) = draft
                .layers
                .iter_mut()
                .find(|l| l.id == item.id && eligible(l, self.canvas, &self.timeline))
            else {
                return false;
            };
            let Some(bounds) = self.timeline.bounds_mut(layer, self.canvas) else {
                return false;
            };
            *bounds = item.bounds;
        }
        if draft == self.draft {
            return false;
        }
        if let Err(e) = draft.validate() {
            self.note = Some(e);
            return false;
        }
        self.draft = draft;
        true
    }
    fn select(&mut self, id: u32) {
        self.note = None;
        if self.ids.contains(&id) {
            self.ids.retain(|&n| n != id);
        } else {
            self.ids.push(id);
        }
    }
    fn hit(&self, area: egui::Rect, pos: egui::Pos2) -> Option<u32> {
        self.draft
            .layers
            .iter()
            .rev()
            .find(|l| {
                eligible(l, self.canvas, &self.timeline)
                    && overlay::screen(area, displayed(l, self.canvas, self.clock())).contains(pos)
            })
            .map(|l| l.id)
    }
    fn begin(&mut self, area: egui::Rect, pos: egui::Pos2, tools: &Tools) {
        let members = self.positions();
        let Some(original) = envelope(&members) else {
            return;
        };
        let rect = overlay::screen(area, original);
        let grip = overlay::hit(rect, pos).or_else(|| rect.contains(pos).then_some(MOVE));
        let Some(grip) = grip else {
            return;
        };
        self.note = None;
        self.drag = Some(Drag {
            members,
            original,
            screen: area,
            grip,
            start: pos,
            guides: tools.excluding(&self.draft, &self.ids, self.canvas, self.clock()),
            last: Placement {
                bounds: original,
                guides: [None, None],
            },
        });
    }

    pub(in crate::relay::scenes) fn interact(
        &mut self,
        ui: &mut egui::Ui,
        res: &egui::Response,
        tools: &Tools,
    ) -> bool {
        let area = res.rect;
        if res.clicked()
            && let Some(id) = res
                .interact_pointer_pos()
                .and_then(|pos| self.hit(area, pos))
        {
            self.select(id);
        }
        if res.drag_started_by(egui::PointerButton::Primary)
            && let Some(pos) = ui.input(|i| i.pointer.press_origin())
        {
            self.begin(area, pos, tools);
        }
        let mut changed = false;
        if let Some(mut drag) = self.drag.take() {
            let released = res.drag_stopped_by(egui::PointerButton::Primary);
            let pos = res
                .interact_pointer_pos()
                .or_else(|| ui.input(|i| i.pointer.latest_pos()));
            if drag.screen.size() == area.size()
                && (res.dragged_by(egui::PointerButton::Primary) || released)
                && ui.input(|i| i.focused && !i.key_pressed(egui::Key::Escape))
                && let Some(pos) = pos
            {
                let mods = ui.input(|i| i.modifiers);
                let guides = if tools.snap && !mods.alt {
                    drag.guides.as_slice()
                } else {
                    &[]
                };
                let hit = geometry::solve(
                    drag.original,
                    drag.grip,
                    pos - drag.start,
                    area.size(),
                    mods.shift,
                    guides,
                );
                match transform(&drag.members, hit.bounds) {
                    Ok(items) => {
                        self.note = None;
                        changed = self.write(&items);
                        drag.last = hit;
                    }
                    Err(e) => {
                        self.note = Some(e);
                        if released {
                            changed = self.write(&drag.members);
                        }
                    }
                }
                if !released {
                    self.drag = Some(drag);
                }
            } else {
                changed = self.write(&drag.members);
            }
        }
        let p = ui.painter_at(area);
        if tools.margin > 0 {
            overlay::margin(&p, area, tools.margin);
        }
        let items = self.positions();
        if let Some(bounds) = envelope(&items) {
            for member in items {
                overlay::outline(&p, overlay::screen(area, member.bounds), false);
            }
            let rect = overlay::screen(area, bounds);
            overlay::outline(&p, rect, true);
            if let Some(d) = &self.drag {
                ui.ctx().set_cursor_icon(overlay::cursor(d.grip));
                overlay::readout(&p, area, d.last);
            } else if let Some(pos) = res.hover_pos() {
                if let Some(grip) = overlay::hit(rect, pos) {
                    ui.ctx().set_cursor_icon(overlay::cursor(grip));
                } else if rect.contains(pos) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
            }
        }
        changed
    }
}

pub(in crate::relay::scenes) enum Outcome {
    Stay,
    Changed,
    Cancel,
    Apply,
}

impl Group {
    fn selection(&mut self, ui: &mut egui::Ui) {
        let mut picked = None;
        egui::ScrollArea::vertical()
            .id_salt("arrange-layers")
            .max_height(104.)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("全选可排版图层").clicked() {
                        self.ids = self
                            .draft
                            .layers
                            .iter()
                            .filter(|l| eligible(l, self.canvas, &self.timeline))
                            .map(|l| l.id)
                            .collect();
                        self.note = None;
                    }
                    if ui.button("清空选择").clicked() {
                        self.ids.clear();
                        self.note = None;
                    }
                    for layer in self.draft.layers.iter().rev() {
                        let text = format!("{} #{}", layer_kind(layer), layer.id);
                        let can = eligible(layer, self.canvas, &self.timeline);
                        let toggle = egui::Button::selectable(self.ids.contains(&layer.id), text);
                        if ui.add_enabled(can, toggle).clicked() {
                            picked = Some(layer.id);
                        }
                    }
                });
            });
        if let Some(id) = picked {
            self.select(id);
        }
    }

    fn operations(
        &self,
        ui: &mut egui::Ui,
        tools: &mut Tools,
    ) -> Option<Result<Vec<Member>, &'static str>> {
        use Edge::*;
        let mut items = self.positions();
        let mut updated = None;
        ui.horizontal_wrapped(|ui| {
            ui.label("选区内对齐");
            for (label, axis, edge) in [
                ("靠左", Axis::X, Start),
                ("水平居中", Axis::X, Middle),
                ("靠右", Axis::X, End),
                ("靠上", Axis::Y, Start),
                ("垂直居中", Axis::Y, Middle),
                ("靠下", Axis::Y, End),
            ] {
                if ui
                    .add_enabled(items.len() >= 2, egui::Button::new(label))
                    .clicked()
                {
                    axis.align(&mut items, edge);
                    updated = Some(Ok(items.clone()));
                }
            }
            for (label, axis) in [("水平等距", Axis::X), ("垂直等距", Axis::Y)] {
                if ui
                    .add_enabled(items.len() >= 3, egui::Button::new(label))
                    .clicked()
                {
                    updated = Some(axis.distribute(&mut items).map(|_| items.clone()));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            tools.guides_ui(ui);
            if let Some(rect) = envelope(&items) {
                ui.menu_button("整组定位", |ui| {
                    for (label, x, y) in [
                        ("整组靠左", Some(Start), None),
                        ("整组靠右", Some(End), None),
                        ("整组靠上", None, Some(Start)),
                        ("整组靠下", None, Some(End)),
                        ("整组居中", Some(Middle), Some(Middle)),
                    ] {
                        if ui.button(label).clicked() {
                            let mut target = rect;
                            geometry::align(&mut target, tools.margin, x, y);
                            updated = Some(transform(&items, target));
                            ui.close();
                        }
                    }
                });
            }
        });
        updated
    }
    pub(in crate::relay::scenes) fn toolbar(
        &mut self,
        ui: &mut egui::Ui,
        tools: &mut Tools,
        rendered: bool,
    ) -> Outcome {
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if esc && self.drag.is_none() {
            return Outcome::Cancel;
        }
        if let Some(drag) = self.drag.as_ref()
            && (esc
                || ui.input(|i| {
                    !i.focused || (!i.pointer.primary_down() && !i.pointer.any_released())
                }))
        {
            let original = drag.members.clone();
            self.drag = None;
            self.write(&original);
            return Outcome::Changed;
        }
        let mut result = Outcome::Stay;
        let updated = ui
            .add_enabled_ui(self.drag.is_none(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.heading("多选排版");
                    let canvas = self.canvas.label();
                    ui.label(format!(
                        "{canvas} · {} ms · 已选 {} 层",
                        self.time,
                        self.ids.len()
                    ));
                    let changed = rendered && self.source != self.draft;
                    if ui
                        .add_enabled(changed, egui::Button::new("应用排版"))
                        .clicked()
                    {
                        result = Outcome::Apply;
                    }
                    if ui.button("取消排版").clicked() {
                        result = Outcome::Cancel;
                    }
                    if ui.button("重置排版").clicked() {
                        self.draft = self.source.clone();
                        self.note = None;
                        result = Outcome::Changed;
                    }
                });
                ui.weak("点图层或画布增减选择。拖动外框移动整组，拖动控制点缩放。");
                ui.weak("Shift 拖角保持比例，Alt 暂停吸附。Esc 取消拖动或退出排版。");
                ui.weak("只改当前画幅的起点或关键帧。锁定、隐藏、透明和纯音频图层不可选。");
                self.selection(ui);
                self.operations(ui, tools)
            })
            .inner;
        match updated {
            Some(Ok(items)) => {
                self.note = None;
                if self.write(&items) {
                    result = Outcome::Changed;
                }
            }
            Some(Err(e)) => self.note = Some(e),
            None => {}
        }
        if let Some(note) = self.note {
            ui.colored_label(ui.visuals().warn_fg_color, note);
        }
        result
    }
}

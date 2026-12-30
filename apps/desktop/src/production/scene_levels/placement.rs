//! Stage position changes without opening devices or mutating the deck.
mod canvas;
mod memory;
pub(crate) use memory::Command;
#[cfg(test)]
mod tests;
use super::{BTreeMap, CANVASES, Canvas, MAX_MS, Target, Value, egui};
use crate::relay::scenes::Diagram;
use orange_program::scene::{
    Rect,
    live_layers::placement::{Change, Edit, Goal, Status, View},
};

type Key = (u32, Canvas);
#[derive(Default)]
pub(crate) struct Panel {
    open: bool,
    draft: Option<Draft>,
}
struct Draft {
    target: Target,
    mix_revision: u64,
    selected: Key,
    goals: BTreeMap<Key, Goal>,
    levels: BTreeMap<Key, u8>,
    diagram: Diagram,
    duration: u16,
    review: Option<Edit>,
    memory: Option<memory::Request>,
}
impl Panel {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        scene: &Value,
        gate: Option<u64>,
        enabled: bool,
    ) -> Option<Command> {
        let (Some(session), Some(version), Some(gate), Ok(status)) = (
            session,
            scene["version"].as_u64(),
            gate,
            serde_json::from_value::<Status>(scene["placement"].clone()),
        ) else {
            self.draft = None;
            return None;
        };
        if scene["pending"] != false || status.views.is_empty() || !status.valid() {
            self.draft = None;
            return None;
        }
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut self.open, "现场布局");
            let count = status
                .views
                .iter()
                .filter(|v| matches!(v.target, Goal::Fixed { .. }))
                .count();
            if status.pending {
                ui.spinner();
                ui.label("等待画面确认");
            } else if status.last.as_ref().is_some_and(|e| !e.applied) {
                ui.colored_label(ui.visuals().warn_fg_color, "本次布局调整已取消");
            }
            if count > 0 {
                ui.label(format!("已调整 {count} 个画幅位置"));
            }
        });
        if !self.open || !enabled || status.pending {
            self.draft = None;
            return None;
        }
        // Legacy workers still support position-only edits. Never silently
        // discard a staged fade to make a stale review into a plain move.
        let mix = (scene["placement_levels"]["version"] == 1)
            .then(|| serde_json::from_value::<super::Status>(scene["layer_mix"].clone()).ok())
            .flatten()
            .filter(|m| !m.pending && m.revision == status.mix_revision);
        let undo_levels = scene["placement_levels"]["undo_levels"] == true;
        let target = Target {
            session: session.into(),
            version,
            gate,
            revision: status.revision,
        };
        if self.draft.as_ref().is_some_and(|d| {
            d.target != target
                || d.mix_revision != status.mix_revision
                || (!d.levels.is_empty() && mix.is_none())
        }) {
            self.draft = None;
        }
        let draft = self.draft.get_or_insert_with(|| {
            let first = status.views[0];
            Draft {
                target,
                mix_revision: status.mix_revision,
                selected: (first.layer, first.canvas),
                goals: BTreeMap::new(),
                levels: BTreeMap::new(),
                diagram: Default::default(),
                duration: 300,
                review: None,
                memory: None,
            }
        });
        let send = ui
            .push_id(
                ("on-air-placement", session, version, gate, status.revision),
                |ui| {
                    ui.group(|ui| {
                        if draft.review.is_none() {
                            if let Some(shelf) = memory::Shelf::read(scene, &status, mix.as_ref()) {
                                if draft.memory.is_some() {
                                    return shelf.confirm(ui, draft, &status).map(Command::Memory);
                                }
                                shelf.show(ui, draft, &status);
                                if draft.memory.is_some() {
                                    return None;
                                }
                            } else {
                                draft.memory = None;
                            }
                        }
                        draft
                            .controls(ui, &status, mix.as_ref(), undo_levels)
                            .map(Command::Move)
                    })
                    .inner
                },
            )
            .inner;
        if matches!(send, Some(Command::Move(_))) {
            self.draft = None;
        }
        send
    }
}

impl Draft {
    fn goal(&self, view: &View) -> Goal {
        self.goals
            .get(&(view.layer, view.canvas))
            .copied()
            .unwrap_or(view.target)
    }
    fn changes(&self, status: &Status) -> Vec<Change> {
        status
            .views
            .iter()
            .filter_map(|v| {
                let goal = self.goal(v);
                (goal != v.target).then_some(Change {
                    layer: v.layer,
                    canvas: v.canvas,
                    goal,
                })
            })
            .collect()
    }
    fn level_controls(&mut self, ui: &mut egui::Ui, mix: &super::Status) {
        let (layer, canvas) = self.selected;
        let Some(level) = mix
            .rows
            .iter()
            .find(|r| r.layer == layer)
            .and_then(|r| r.level(canvas))
        else {
            return;
        };
        let mut value = self
            .levels
            .get(&self.selected)
            .copied()
            .unwrap_or(level.target);
        ui.horizontal_wrapped(|ui| {
            ui.label("同步强度");
            ui.weak(format!(
                "原不透明度 {}% · 当前强度 {}%",
                level.original,
                (level.current + 50) / 100
            ));
            ui.add(egui::DragValue::new(&mut value).range(0..=100).suffix("%"));
            for (n, label) in [(0, "淡出隐藏"), (50, "降到一半"), (100, "恢复原强度")]
            {
                ui.selectable_value(&mut value, n, label);
            }
            if value != level.target && ui.small_button("取消此处强度").clicked() {
                value = level.target;
            }
        });
        if value == level.target {
            self.levels.remove(&self.selected);
        } else {
            self.levels.insert(self.selected, value);
        }
    }

    fn undo(&mut self, status: &Status, levels: &[super::Change]) {
        self.goals = status
            .previous
            .iter()
            .map(|c| ((c.layer, c.canvas), c.goal))
            .collect();
        self.levels.clear();
        for c in levels {
            for side in CANVASES {
                if let Some(value) = c.value(side) {
                    self.levels.insert((c.layer, side), value);
                }
            }
        }
    }

    fn prepare(&self, status: &Status) -> Edit {
        let mut levels = BTreeMap::<u32, super::Change>::new();
        for (&(layer, canvas), &value) in &self.levels {
            let change = levels.entry(layer).or_insert_with(|| super::Change {
                layer,
                ..Default::default()
            });
            change.set(canvas, value);
        }
        Edit {
            version: self.target.version,
            gate: self.target.gate,
            revision: self.target.revision,
            mix_revision: self.mix_revision,
            duration_ms: self.duration,
            levels: levels.into_values().collect(),
            changes: self.changes(status),
        }
    }
    fn controls(
        &mut self,
        ui: &mut egui::Ui,
        status: &Status,
        mix: Option<&super::Status>,
        undo_levels: bool,
    ) -> Option<Edit> {
        if let Some(review) = &self.review {
            ui.strong(format!(
                "核对现场布局 · {} 处 · {} ms",
                review.changes.len(),
                review.duration_ms
            ));
            ui.weak("坐标和宽高均为画布千分比。确认后横竖屏同时应用，仅影响本次出场。");
            if !review.levels.is_empty() {
                ui.strong("位置和强度将在同一帧开始变化");
                ui.weak("强度按原画面不透明度叠加计算。0% 隐藏画面，声音和采集继续。");
            }
            canvas::review(ui, status, review);
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "移动或缩小图层可能露出下方内容。请核对推流和录像画面。",
            );
            let (send, back) = ui
                .horizontal_wrapped(|ui| {
                    (
                        ui.button("确认调整播出布局").clicked(),
                        ui.button("返回布局设置").clicked(),
                    )
                })
                .inner;
            if send {
                return self.review.take();
            }
            if back {
                self.review = None;
            }
            return None;
        }
        ui.weak("位置示意 · 灰框为当前位置，带控制点的是草稿。拖动内部移动，拖动边角缩放。Shift 锁定比例，Alt 关闭吸附。");
        let before = self.selected;
        let current = status
            .views
            .iter()
            .find(|v| (v.layer, v.canvas) == before)?;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("source")
                .selected_text(format!("#{} {}", current.layer, current.source.label()))
                .show_ui(ui, |ui| {
                    for (i, v) in status.views.iter().enumerate() {
                        if status.views[..i].iter().any(|other| other.layer == v.layer) {
                            continue;
                        }
                        let selected = before.0 == v.layer;
                        if ui
                            .selectable_label(
                                selected,
                                format!("#{} {}", v.layer, v.source.label()),
                            )
                            .clicked()
                        {
                            let side = if status
                                .views
                                .iter()
                                .any(|s| s.layer == v.layer && s.canvas == before.1)
                            {
                                before.1
                            } else {
                                v.canvas
                            };
                            self.selected = (v.layer, side);
                        }
                    }
                });
            for canvas in CANVASES {
                if status
                    .views
                    .iter()
                    .any(|v| v.layer == self.selected.0 && v.canvas == canvas)
                {
                    ui.selectable_value(&mut self.selected.1, canvas, canvas.label());
                }
            }
        });
        if before != self.selected {
            self.diagram = Default::default();
        }
        let selected = status
            .views
            .iter()
            .find(|v| (v.layer, v.canvas) == self.selected)?;
        let others = status
            .views
            .iter()
            .filter(|v| v.canvas == selected.canvas && v.layer != selected.layer)
            .map(|v| self.goal(v).bounds(v.authored))
            .collect::<Vec<_>>();
        let goal = self.goal(selected);
        if let Some(next) = canvas::edit(ui, selected, goal, &others, &mut self.diagram) {
            self.goals.insert(self.selected, next);
        }
        if let Some(mix) = mix {
            self.level_controls(ui, mix);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("移动时长");
            for (ms, label) in [
                (0, "立即到位"),
                (300, "300 ms"),
                (600, "600 ms"),
                (1000, "1 秒"),
            ] {
                ui.selectable_value(&mut self.duration, ms, label);
            }
            ui.add(
                egui::DragValue::new(&mut self.duration)
                    .range(0..=MAX_MS)
                    .suffix(" ms"),
            );
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !status.previous.is_empty(),
                    egui::Button::new("撤回上次布局"),
                )
                .clicked()
            {
                let previous = mix
                    .filter(|_| undo_levels)
                    .map_or(&[][..], |m| m.previous.as_slice());
                self.undo(status, previous);
            }
            if ui.button("全部跟随原布局").clicked() {
                self.levels.clear();
                self.goals = status
                    .views
                    .iter()
                    .map(|v| ((v.layer, v.canvas), Goal::Authored {}))
                    .collect();
            }
            if ui.button("放弃布局草稿").clicked() {
                self.goals.clear();
                self.levels.clear();
            }
        });
        if undo_levels && mix.is_some() {
            ui.weak("撤回上次布局时，同时还原该次调整前的强度。");
        }
        let edit = self.prepare(status);
        if !edit.levels.is_empty() {
            ui.label(format!("待同步 {} 处强度", self.levels.len()));
            if edit.changes.is_empty() {
                ui.weak("请至少调整一处位置或大小。只改强度可使用「现场图层」。");
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("待调整 {} 处", edit.changes.len()));
            if ui
                .add_enabled(!edit.changes.is_empty(), egui::Button::new("核对布局调整…"))
                .clicked()
            {
                self.review = Some(edit);
            }
        });
        None
    }
}

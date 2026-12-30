//! The desk can review a shot but cannot write arbitrary layer data into
//! a memory. The worker rechecks every version before changing anything.
use super::{Draft, Edit, Status, Value, canvas, egui};
pub(super) use orange_program::scene::live_layers::placement::memory::Request;
use orange_program::scene::live_layers::placement::memory::{Action, Bank, Shot};

pub(crate) enum Command {
    Move(Edit),
    Memory(Request),
}

impl Command {
    pub(crate) fn command(&self) -> Value {
        match self {
            Self::Move(edit) => serde_json::json!({"command":"place_layers","edit":edit}),
            Self::Memory(edit) => serde_json::json!({"command":"layout_memory","edit":edit}),
        }
    }
}

pub(super) struct Shelf {
    bank: Bank,
    current: Shot,
}

impl Shelf {
    pub(super) fn read(
        scene: &Value,
        status: &Status,
        mix: Option<&super::super::Status>,
    ) -> Option<Self> {
        Some(Self {
            bank: serde_json::from_value(scene["layout_memory"].clone()).ok()?,
            current: Shot::capture(status, mix?)?,
        })
    }

    fn request(&self, draft: &Draft, slot: u8, operation: Action) -> Request {
        Request {
            version: draft.target.version,
            gate: draft.target.gate,
            revision: draft.target.revision,
            mix_revision: draft.mix_revision,
            memory_revision: self.bank.revision,
            slot,
            operation,
        }
    }

    pub(super) fn show(&self, ui: &mut egui::Ui, draft: &mut Draft, status: &Status) {
        let duration_ms = draft.duration;
        let dirty = !draft.levels.is_empty() || !draft.changes(status).is_empty();
        ui.collapsing("本次出场的布局记忆", |ui| {
            ui.weak("保存所有可调整画幅的目标位置和强度。调用沿用下方移动时长。切场后清空。");
            if dirty {
                ui.label("请先应用或放弃布局草稿。");
            }
            ui.add_enabled_ui(!dirty, |ui| {
                for (i, saved) in self.bank.slots.iter().enumerate() {
                    let name = char::from(b'A' + i as u8);
                    ui.horizontal_wrapped(|ui| {
                        let mut choose = |ui: &mut egui::Ui, label: String, op: Action| {
                            if ui.button(label).clicked() {
                                draft.memory = Some(self.request(draft, i as u8, op));
                            }
                        };
                        if let Some(shot) = saved {
                            if shot == &self.current {
                                ui.strong(format!("布局 {name} · 当前"));
                            } else {
                                let action = Action::Recall { duration_ms };
                                choose(ui, format!("调用布局 {name}…"), action);
                                choose(ui, format!("覆盖布局 {name}…"), Action::Replace);
                            }
                            choose(ui, format!("清除布局 {name}…"), Action::Clear);
                        } else {
                            choose(ui, format!("保存布局 {name}…"), Action::Save);
                        }
                    });
                }
            });
        });
    }

    pub(super) fn confirm(
        &self,
        ui: &mut egui::Ui,
        draft: &mut Draft,
        status: &Status,
    ) -> Option<Request> {
        let request = draft.memory?;
        let index = usize::from(request.slot);
        let saved = self.bank.slots.get(index);
        if self.request(draft, request.slot, request.operation) != request || saved.is_none() {
            draft.memory = None;
            ui.label("布局记忆已变化，请重新核对。");
            return None;
        }
        let name = char::from(b'A' + request.slot);
        let verb = match request.operation {
            Action::Save => "保存",
            Action::Replace => "覆盖",
            Action::Clear => "清除",
            Action::Recall { duration_ms } => {
                let Some(edit) = saved
                    .and_then(Option::as_ref)
                    .and_then(|shot| shot.recall(&self.current, request))
                else {
                    draft.memory = None;
                    ui.label("当前布局无需调整或画幅已变化。");
                    return None;
                };
                ui.strong(format!("调用布局 {name} · {duration_ms} ms"));
                canvas::review(ui, status, &edit);
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "请核对强度和位置。隐藏或缩小图层可能露出下方内容。声音不变。",
                );
                "调用"
            }
        };
        if !matches!(request.operation, Action::Recall { .. }) {
            ui.strong(format!("{verb}布局 {name}"));
            if !matches!(request.operation, Action::Clear) {
                ui.label(format!(
                    "保存 {} 个画幅的目标值。移动中保存终点，原布局动画继续跟随时间。",
                    status.views.len()
                ));
            }
            if !matches!(request.operation, Action::Save) {
                ui.weak("原记忆会丢失。");
            }
            ui.weak("不会改变正在播出的画面。");
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(format!("确认{verb}布局 {name}")).clicked() {
                return draft.memory.take();
            }
            if ui.button("取消记忆操作").clicked() {
                draft.memory = None;
            }
            None
        })
        .inner
    }
}

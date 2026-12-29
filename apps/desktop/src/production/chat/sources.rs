//! An explicit selection belongs to one pending comment and one live
//! connection. A reconnect, withdrawal or presenter change invalidates it.
use super::{AnswerMode, Desk, RowId, connection, egui, inbox, now};
use orange_program::materials::{Catalog, Picks};
use serde_json::Value;
pub(super) mod list;
#[cfg(test)]
mod tests;
const STALE: &str = "原评论、连接或主持状态已变化，已清除本次资料选择";

#[derive(PartialEq, Eq)]
struct Scope {
    session: String,
    link: i64,
    epoch: u64,
    host: u64,
    scene: u64,
    standby: u64,
    renderer: u64,
}

pub(super) struct Picker {
    row: RowId,
    scope: Scope,
    slots: Vec<u8>,
    filter: String,
}

impl Picker {
    fn current<'a>(&self, desk: &'a Desk, s: &Value) -> Option<&'a inbox::Row> {
        let (scope, row) = desk.source_scope(self.row, s)?;
        (scope == self.scope).then_some(row)
    }
    #[cfg(test)]
    fn choose(&mut self, slot: u8) {
        list::choose(&mut self.slots, slot);
    }
    fn show(&mut self, ui: &mut egui::Ui, question: &str, library: &Catalog) {
        ui.strong(format!(
            "{} · 为这条评论指定资料",
            super::rehearsal::label(self.row.target)
        ));
        ui.label(question);
        ui.weak("只用于本次选答。请核对问题指的是哪件商品，最多选 3 条。");
        ui.push_id(
            ("comment-materials", self.row.target, self.row.serial),
            |ui| {
                list::show(ui, question, library, &mut self.slots, &mut self.filter);
            },
        );
    }
}

impl Desk {
    fn source_scope(&self, id: RowId, s: &Value) -> Option<(Scope, &inbox::Row)> {
        let src = self.sources.get(&id.target)?;
        if s["answer_sources_version"] != 1
            || self.library.cards.is_empty()
            || !src.connected()
            || !src.reading
            || s["source"] != "publishing"
            || s["handoff"]["human"] != false
            || s["handoff"]["pending"] != false
            || s["standby"]["active"] != false
            || s["standby"]["pending"] != false
            || s["standby"]["fallback"] == true
        {
            return None;
        }
        let (scene, renderer) = if s["mode"] == "native" && s["programme"]["rendering"] == true {
            (0, s["programme"]["renderer_pid"].as_u64()?)
        } else if s["scene"]["pending"] == false && s["scene"]["host_present"] == true {
            (
                s["scene"]["version"].as_u64()?,
                s["scene"]["renderer_pid"].as_u64()?,
            )
        } else {
            return None;
        };
        let row = src
            .inbox
            .pending
            .iter()
            .find(|m| m.serial == id.serial && m.at >= now() - 600)?;
        Some((
            Scope {
                session: s["session_id"].as_str()?.into(),
                link: connection(s, id.target)?,
                epoch: src.poll_epoch,
                host: s["handoff"]["revision"].as_u64()?,
                scene,
                standby: s["standby"]["revision"].as_u64()?,
                renderer,
            },
            row,
        ))
    }

    pub(super) fn open_picker(&mut self, id: RowId, s: &Value) -> Result<(), &'static str> {
        let (scope, _) = self.source_scope(id, s).ok_or(STALE)?;
        self.picking = Some(Picker {
            row: id,
            scope,
            slots: vec![],
            filter: String::new(),
        });
        self.note.clear();
        Ok(())
    }
    pub(super) fn refresh_picker(&mut self, s: &Value, stopping: bool) {
        if self
            .picking
            .as_ref()
            .is_some_and(|p| stopping || p.current(self, s).is_none())
        {
            self.picking = None;
            self.note = STALE.into();
        }
    }
    fn submit_picks(
        &mut self,
        s: &Value,
        revision: u64,
        mode: AnswerMode,
        send: impl FnOnce(Value) -> bool,
    ) -> Result<(), &'static str> {
        self.refresh_picker(s, false);
        let picker = self
            .picking
            .as_ref()
            .filter(|p| p.scope.host == revision)
            .ok_or(STALE)?;
        let picks = self
            .library
            .pick(&picker.slots)
            .ok_or("请选择 1 至 3 条本场已审核资料")?;
        self.submit_answer(picker.row, s, revision, mode, Some(picks), send)
    }
    pub(super) fn picker_ui(
        &mut self,
        ui: &mut egui::Ui,
        s: &Value,
        revision: Option<u64>,
        send: impl FnOnce(Value) -> bool,
    ) {
        let Some(mut picker) = self.picking.take() else {
            return;
        };
        let Some(row) = picker.current(self, s) else {
            self.note = STALE.into();
            return;
        };
        picker.show(ui, &row.text, &self.library);
        let ready = revision == Some(picker.scope.host) && !self.busy() && !picker.slots.is_empty();
        let model = self.model.trim();
        let mut action = None;
        let mut cancel = false;
        ui.weak("模型拟答使用已选资料的名称和事实，不追加自动匹配。人工拟答不调用模型。两种方式都要审核。");
        if model.is_empty() {
            ui.weak("如需模型拟答，请先在上方填写本机模型名称。");
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    ready && !model.is_empty() && model.len() <= 256,
                    egui::Button::new("按指定资料生成待审回答"),
                )
                .clicked()
            {
                action = Some(AnswerMode::Model);
            }
            if ui
                .add_enabled(
                    ready && s["manual_answer_version"] == 1,
                    egui::Button::new("按指定资料人工拟答"),
                )
                .clicked()
            {
                action = Some(AnswerMode::Operator);
            }
            cancel = ui.button("取消选资料").clicked();
        });
        if cancel {
            self.note.clear();
            return;
        }
        self.picking = Some(picker);
        if let (Some(mode), Some(rev)) = (action, revision)
            && let Err(e) = self.submit_picks(s, rev, mode, send)
        {
            self.note = e.into();
        }
    }
}

//! An explicit selection belongs to one pending comment and one live
//! connection. A reconnect, withdrawal or presenter change invalidates it.
use super::{AnswerMode, Desk, RowId, connection, egui, inbox, now};
use orange_program::materials::{Catalog, Picks};
use serde_json::Value;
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
    fn choose(&mut self, slot: u8) {
        if self.slots.contains(&slot) {
            self.slots.retain(|&v| v != slot);
        } else if self.slots.len() < Picks::LIMIT {
            self.slots.push(slot);
        }
    }
    fn show(&mut self, ui: &mut egui::Ui, question: &str, library: &Catalog) {
        ui.strong(format!(
            "{} · 为这条评论指定资料",
            super::rehearsal::label(self.row.target)
        ));
        ui.label(question);
        ui.weak("只用于本次选答。请核对问题指的是哪件商品，最多选 3 条。");
        let hints = library.lookup(question, None);
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .desired_width(210.)
                    .hint_text("搜索编号、名称、别名或事实")
                    .char_limit(128),
            );
            ui.label(format!("已选 {} / {}", self.slots.len(), Picks::LIMIT));
            if ui.small_button("清除选择").clicked() {
                self.slots.clear();
            }
        });
        let query = self.filter.trim().to_lowercase();
        let mut choices = library
            .cards
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.approved
                    && (query.is_empty()
                        || [&c.code, &c.title, &c.aliases, &c.facts]
                            .iter()
                            .any(|v| v.to_lowercase().contains(&query)))
            })
            .map(|(i, c)| {
                (
                    hints
                        .iter()
                        .position(|h| h.code == c.code)
                        .unwrap_or(usize::MAX),
                    i as u8,
                    c,
                )
            })
            .collect::<Vec<_>>();
        choices.sort_by_key(|(rank, _, _)| *rank);
        if choices.is_empty() {
            ui.weak("没有符合条件的已审核资料");
        }
        egui::ScrollArea::vertical()
            .id_salt(("source-list", self.row.target, self.row.serial))
            .max_height(162.)
            .show(ui, |ui| {
                for (rank, slot, c) in choices {
                    ui.push_id(slot, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let mut selected = self.slots.contains(&slot);
                            if ui
                                .add_enabled(
                                    selected || self.slots.len() < Picks::LIMIT,
                                    egui::Checkbox::new(
                                        &mut selected,
                                        format!("{} · {} · {}", c.kind.label(), c.code, c.title),
                                    ),
                                )
                                .on_hover_text(&c.facts)
                                .changed()
                            {
                                self.choose(slot);
                            }
                            if rank != usize::MAX {
                                ui.strong("相关");
                            }
                        })
                    });
                }
            });
        // Always include the final list, even when the search hides a checked row.
        if !self.slots.is_empty() {
            let mut remove = None;
            egui::ScrollArea::vertical()
                .max_height(172.)
                .id_salt(("source-check", self.row.target, self.row.serial))
                .show(ui, |ui| {
                    for &slot in &self.slots {
                        let Some(card) =
                            library.cards.get(usize::from(slot)).filter(|c| c.approved)
                        else {
                            continue;
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!("已选 · {} · {}", card.code, card.title));
                            if ui.small_button("移除").clicked() {
                                remove = Some(slot);
                            }
                        });
                        ui.label(&card.facts);
                    }
                });
            if let Some(slot) = remove {
                self.choose(slot);
            }
        }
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

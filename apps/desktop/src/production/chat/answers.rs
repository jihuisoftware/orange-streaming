//! Local context for the active comment. For a manual draft the question
//! and all text edits stay here until the operator approves the answer.
#[cfg(test)]
mod tests;
use super::{AnswerMode, Desk, RowId, connection, egui};
use orange_program::materials::{Card, Catalog, Picks};
use serde_json::Value;

pub(super) struct Selection {
    number: u64,
    row: RowId,
    link: i64,
    question: String,
    matches: Vec<String>,
    mode: AnswerMode,
    picks: Option<Picks>,
}

impl Selection {
    pub(super) fn new(
        number: u64,
        row: RowId,
        link: i64,
        question: &str,
        library: &Catalog,
        mode: AnswerMode,
        picks: Option<Picks>,
    ) -> Self {
        // Match only this question. Never inherit a previous customer's product.
        let matches = library
            .lookup(question, None)
            .into_iter()
            .map(|c| c.code)
            .collect();
        Self {
            number,
            row,
            link,
            question: question.to_owned(),
            matches,
            mode,
            picks,
        }
    }
    fn matches(&self, cue: &Value) -> bool {
        let tag = &cue["comment"];
        let exact = match &self.picks {
            Some(p) => cue["picked_slots"] == serde_json::json!(p.slots),
            None => cue["picked_slots"].is_null(),
        };
        exact
            && (cue["manual"] == true) == (self.mode == AnswerMode::Operator)
            && matches!(cue["state"].as_str(), Some("thinking" | "awaiting_review"))
            && tag["target"] == self.row.target
            && tag["number"] == self.number
            && tag["connection"] == self.link
    }
}

pub(super) fn choices(
    ui: &mut egui::Ui,
    text: &mut String,
    library: &Catalog,
    hints: &[String],
    selection: u64,
) {
    let mut choices = library
        .cards
        .iter()
        .filter(|c| c.approved)
        .map(|card| {
            (
                hints
                    .iter()
                    .position(|k| *k == card.code)
                    .unwrap_or(usize::MAX),
                card,
            )
        })
        .collect::<Vec<_>>();
    if choices.is_empty() {
        return;
    }
    choices.sort_by_key(|(n, _)| *n);
    let replace = if text.is_empty() {
        "填入"
    } else {
        "替换为"
    };
    egui::ScrollArea::vertical()
        .max_height(174.)
        .id_salt(("answer-materials", selection))
        .show(ui, |ui| {
            for (i, (rank, c)) in choices.into_iter().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if rank != usize::MAX {
                            ui.strong("相关");
                        }
                        ui.label(&c.title);
                        if !c.script.trim().is_empty()
                            && ui
                                .button(format!("{replace}话术"))
                                .on_hover_text(&c.script)
                                .clicked()
                        {
                            text.clone_from(&c.script);
                        }
                        if ui
                            .button(format!("{replace}事实"))
                            .on_hover_text(&c.facts)
                            .clicked()
                        {
                            text.clone_from(&c.facts);
                        }
                    });
                });
            }
        });
}
impl Desk {
    pub(super) fn take_draft(&self, s: &Value) -> Option<Value> {
        let cue = &s["cue"];
        let local = self.answer.as_ref()?;
        if self.busy()
            || s["source"] != "publishing"
            || s["handoff"]["human"] != false
            || s["handoff"]["pending"] != false
            || s["standby"]["active"] != false
            || s["standby"]["pending"] != false
            || s["standby"]["fallback"] == true
            || cue["state"] != "thinking"
            || cue["draft_control"] != true
            || local.mode != AnswerMode::Model
            || !local.matches(cue)
            || !self.reviewable(cue)
            || connection(s, local.row.target) != Some(local.link)
        {
            return None;
        }
        let generation = cue["generation"].as_u64()?;
        let host = s["handoff"]["revision"].as_u64()?;
        Some(
            serde_json::json!({"command":"take_draft","generation":generation,
            "host_revision":host,"comment":cue["comment"]}),
        )
    }

    pub(crate) fn bind_materials(&mut self, cards: &[Card]) {
        self.picking = None;
        self.answer = None;
        self.library = Catalog {
            cards: cards.iter().filter(|c| c.approved).cloned().collect(),
        };
        self.catalogue_digest = self.library.broadcast_digest();
    }
    pub(in crate::production) fn quick_lines(&self, ui: &mut egui::Ui, text: &mut String) {
        if self.library.cards.is_empty() {
            return;
        }
        ui.collapsing("从已审资料填入插播内容", |ui| {
            ui.weak("先核对插播框中的文字，再点「直接播报」。插播会替换当前角色发言。");
            choices(ui, text, &self.library, &[], 0);
        });
    }
    pub(super) fn refresh_answer(&mut self, s: &Value) {
        if let Some(local) = &self.answer {
            let source = self.sources.get(&local.row.target);
            let valid = source
                .is_some_and(|src| src.connected() && src.inbox.selected(local.number))
                && connection(s, local.row.target) == Some(local.link);
            if !valid || (self.pending.is_none() && !local.matches(&s["cue"])) {
                self.answer = None;
            }
        }
    }

    pub(crate) fn answer_editor(&self, ui: &mut egui::Ui, s: &Value, text: &mut String) -> bool {
        let cue = &s["cue"];
        if !self.reviewable(cue) {
            return false;
        }
        let tag = &cue["comment"];
        if tag.is_null() {
            return cue["guide"].is_null();
        }
        if !tag["target"]
            .as_u64()
            .zip(tag["connection"].as_i64())
            .is_some_and(|(id, link)| connection(s, id as usize) == Some(link))
        {
            return false;
        }
        let Some(local) = self.answer.as_ref().filter(|entry| entry.matches(cue)) else {
            return false;
        };
        if tag["target"] == 0 {
            ui.strong("模拟选答 · 仅本机录像");
        }
        ui.label("原评论 · 审核时核对问题与资料");
        ui.label(&local.question);
        if let Some(picks) = &local.picks {
            let Some(cards) = self.library.resolve(picks) else {
                return false;
            };
            if local.mode == AnswerMode::Model {
                let codes: Vec<_> = cards.iter().map(|c| &c.code).collect();
                if cue["material_refs"] != serde_json::json!(codes) {
                    return false;
                }
            }
            ui.strong("本条指定资料 · 请逐项核对事实");
            egui::ScrollArea::vertical()
                .max_height(155.)
                .id_salt(("answer-facts", local.number))
                .show(ui, |ui| {
                    for card in &cards {
                        ui.strong(format!(
                            "{} · {} · {}",
                            card.kind.label(),
                            card.code,
                            card.title
                        ));
                        ui.label(&card.facts);
                    }
                });
            let subset = Catalog {
                cards: cards.into_iter().cloned().collect(),
            };
            choices(ui, text, &subset, &local.matches, local.number);
        } else if cue["manual"] == true || cue["draft_recovery"].is_string() {
            ui.weak("直接写答复，或填入已审核的房间资料。只播报下方核对后的内容。");
            choices(ui, text, &self.library, &local.matches, local.number);
        }
        true
    }
}

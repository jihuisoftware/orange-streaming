//! Operator responses to one selected comment. The question and the local
//! catalogue remain on this desk. No provider text goes into the request.
#[cfg(test)]
mod tests;
use super::{Desk, RowId, connection, egui};
use orange_program::materials::{Card, Catalog};
use serde_json::Value;

pub(super) struct Selection {
    number: u64,
    row: RowId,
    link: i64,
    question: String,
    matches: Vec<String>,
}

impl Selection {
    pub(super) fn new(
        number: u64,
        row: RowId,
        link: i64,
        question: &str,
        library: &Catalog,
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
        }
    }
    fn matches(&self, cue: &Value) -> bool {
        let tag = &cue["comment"];
        cue["manual"] == true
            && cue["state"] == "awaiting_review"
            && tag["target"] == self.row.target
            && tag["number"] == self.number
            && tag["connection"] == self.link
    }
}

fn choices(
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
    pub(in crate::production) fn bind_materials(&mut self, cards: &[Card]) {
        self.library = Catalog {
            cards: cards.iter().filter(|c| c.approved).cloned().collect(),
        };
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
    pub(super) fn refresh_manual(&mut self, s: &Value) {
        if let Some(local) = &self.manual {
            let source = self.sources.get(&local.row.target);
            let valid = source
                .is_some_and(|src| src.feed.is_some() && src.inbox.selected(local.number))
                && connection(s, local.row.target) == Some(local.link);
            if !valid || (self.pending.is_none() && !local.matches(&s["cue"])) {
                self.manual = None;
            }
        }
    }

    pub(in crate::production) fn answer_editor(
        &self,
        ui: &mut egui::Ui,
        s: &Value,
        text: &mut String,
    ) -> bool {
        let cue = &s["cue"];
        if !self.reviewable(cue) {
            return false;
        }
        let tag = &cue["comment"];
        if tag.is_null() {
            return true;
        }
        if !tag["target"]
            .as_u64()
            .zip(tag["connection"].as_i64())
            .is_some_and(|(id, link)| connection(s, id as usize) == Some(link))
        {
            return false;
        }
        if cue["manual"] == true {
            let Some(local) = self.manual.as_ref().filter(|entry| entry.matches(cue)) else {
                return false;
            };
            ui.label("原评论 · 仅在本机核对");
            ui.label(&local.question);
            ui.weak("直接写答复，或填入已审核的房间资料。只播报下方核对后的内容。");
            choices(ui, text, &self.library, &local.matches, local.number);
        }
        true
    }
}

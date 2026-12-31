//! Choice links stay in the editor. Only a separately approved saved
//! announcement may reach the ordinary card control channel.
use super::super::deck::Single;
use super::{Board, CHANGED, Panel, Phase, Result, Round, Sources, Value, egui, nonce, scenes};
use crate::production::playlist::{CardLibrary, card_label};
use orange_program::scene::card::{Spec, poll::MAX_CHOICES};
use serde::{Deserialize, Serialize};
use std::time::Instant;

pub(super) const MISSING: &str = "关联信息卡已更改或缺失，请保存匹配的卡组或重新关联。";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Key(#[serde(with = "crate::production::playlist::card_hex")] pub(super) [u8; 32]);

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Links(pub(super) [Option<Key>; MAX_CHOICES]);

impl Links {
    pub(super) fn edit(&mut self, ui: &mut egui::Ui, choices: &[String], cards: &CardLibrary) {
        ui.collapsing("关联信息卡（可选）", |ui| {
            ui.weak("唯一领先后可核对对应公告。投票不会自动上屏或朗读。修改选项会清除该项关联。");
            if cards.rows().is_empty() {
                ui.weak("请先在「信息卡编排」保存本房间卡组。");
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !cards.rows().is_empty(),
                        egui::Button::new("按卡组顺序关联"),
                    )
                    .clicked()
                {
                    for (i, slot) in self.0.iter_mut().take(choices.len()).enumerate() {
                        *slot = cards.rows().get(i).map(|(key, _)| Key(*key));
                    }
                }
                if ui.button("清除信息卡关联").clicked() {
                    *self = Self::default();
                }
            });
            for (i, (label, slot)) in choices.iter().zip(&mut self.0).enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{}. {label}", i + 1));
                    let title = match slot {
                        None => "不关联信息卡".to_owned(),
                        Some(Key(key)) => cards
                            .find(*key)
                            .map_or_else(|| "请重选信息卡".to_owned(), |(j, c)| card_label(j, c)),
                    };
                    egui::ComboBox::from_id_salt(("vote-card", i))
                        .selected_text(title)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(slot, None, "不关联信息卡");
                            for (j, (key, card)) in cards.rows().iter().enumerate() {
                                ui.selectable_value(slot, Some(Key(*key)), card_label(j, card))
                                    .on_hover_text(&card.text);
                            }
                        });
                });
            }
        });
    }

    fn key(&self, board: &Board, index: usize) -> Option<Key> {
        *self.0.get(board.original_index(index)?)?
    }
    pub(super) fn describe(&self, ui: &mut egui::Ui, board: &Board, cards: &CardLibrary) {
        for (i, label) in board.choices.iter().enumerate() {
            if let Some(key) = self.key(board, i) {
                match cards.find(key.0) {
                    Some((j, c)) => {
                        ui.weak(format!(
                            "{label} → 信息卡 {}（需另行确认）",
                            card_label(j, c)
                        ));
                    }
                    None => {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!("{label} → 信息卡已失效，本轮无法推荐该卡。"),
                        );
                    }
                }
            }
        }
    }
}

impl Round {
    fn suggestion<'a>(&self, cards: &'a CardLibrary) -> Result<Option<(usize, usize, &'a Spec)>> {
        if self.phase != Phase::Closed {
            return Err(CHANGED);
        }
        let Some(i) = scenes::winner(&self.totals) else {
            return Ok(None);
        };
        let Some(key) = self.cards.key(&self.board, i) else {
            return Ok(None);
        };
        let (page, card) = cards.find(key.0).ok_or(MISSING)?;
        Ok(Some((i, page, card)))
    }

    pub(super) fn offer_card(&self, ui: &mut egui::Ui, cards: &CardLibrary, ready: bool) -> bool {
        if !self.cards.0.iter().any(Option::is_some) {
            return false;
        }
        match self.suggestion(cards) {
            Ok(Some((i, page, card))) => {
                ui.label(format!(
                    "领先选项「{}」· {}",
                    self.board.choices[i],
                    card_label(page, card)
                ));
                return ui
                    .add_enabled(ready, egui::Button::new("预览领先信息卡"))
                    .clicked();
            }
            Ok(None) => {
                ui.weak("无唯一领先选项或领先项未关联信息卡。");
            }
            Err(msg) => {
                ui.colored_label(ui.visuals().warn_fg_color, msg);
            }
        }
        false
    }
}

pub(super) struct Review {
    round_id: String,
    result: Board,
    index: usize,
    card: Single,
}

impl Panel {
    pub(super) fn preview_followup(
        &mut self,
        ctx: &egui::Context,
        sources: &Sources,
        s: &Value,
        cards: &CardLibrary,
    ) -> Result<()> {
        if self.pending_card.is_some() || self.review.is_some() || self.hiding.is_some() {
            return Err(CHANGED);
        }
        let round = self.round.as_ref().ok_or(CHANGED)?;
        round.verify(sources, s)?;
        let (index, _, spec) = round
            .suggestion(cards)?
            .ok_or("需要唯一领先选项和有效的关联信息卡。")?;
        self.followup = Some(Review {
            round_id: round.id.clone(),
            result: round.result()?,
            index,
            card: Single::new(ctx, s, spec)?,
        });
        self.note.clear();
        Ok(())
    }

    fn current_followup(&self, sources: &Sources, s: &Value, cards: &CardLibrary) -> Result<()> {
        let review = self.followup.as_ref().ok_or(CHANGED)?;
        let round = self.round.as_ref().ok_or(CHANGED)?;
        round.verify(sources, s)?;
        let (index, _, spec) = round.suggestion(cards)?.ok_or(CHANGED)?;
        if round.id != review.round_id
            || round.result()? != review.result
            || index != review.index
            || !review.card.current(s, spec)
        {
            return Err(CHANGED);
        }
        Ok(())
    }

    pub(super) fn submit_followup(
        &mut self,
        sources: &Sources,
        s: &Value,
        cards: &CardLibrary,
        send: impl FnOnce(Value) -> bool,
    ) -> Result<()> {
        let current = self.current_followup(sources, s, cards);
        let review = self.followup.take().ok_or(CHANGED)?;
        current?;
        let id = nonce()?;
        if !send(review.card.command(s, &id)?) {
            return Err("控制通路忙，请重新核对信息卡。");
        }
        // The notice has its own id. Closing a vote must never hide an
        // independently approved notice or consume the frozen tally.
        self.pending_card = Some((id, Instant::now()));
        self.note = "已提交关联信息卡，请核对节目监看。".into();
        Ok(())
    }

    pub(super) fn draw_followup(
        &mut self,
        ui: &mut egui::Ui,
        sources: &Sources,
        s: &Value,
        cards: &CardLibrary,
        ready: bool,
        send: &mut impl FnMut(Value) -> bool,
    ) {
        if let Err(e) = self.current_followup(sources, s, cards) {
            self.followup = None;
            self.note = e.into();
            return;
        }
        let review = self.followup.as_mut().unwrap();
        ui.strong(format!(
            "领先选项「{}」· 核对关联公告",
            review.result.choices[review.index]
        ));
        let spoken = review.card.draw(ui, s);
        ui.weak(
            "仅发布公告正文和标题，不会切场或公布票数。结束投票后公告仍会显示至到期或手动撤下。",
        );
        if s["card"]["id"].is_string() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "确认后将替换当前信息卡、投票结果或轮播卡组。",
            );
        }
        let label = if spoken {
            "确认领先信息卡上屏并朗读"
        } else {
            "确认领先信息卡上屏"
        };
        if ui.add_enabled(ready, egui::Button::new(label)).clicked() {
            if let Err(e) = self.submit_followup(sources, s, cards, send) {
                self.note = e.into();
            }
        } else if ui.button("返回票数").clicked() {
            self.followup = None;
        }
    }

    pub(super) fn check_followup(&mut self, s: &Value) {
        if let Some((id, since)) = &self.pending_card {
            if s["card"]["id"] == *id && s["card"]["start_sample_48k"].is_u64() {
                self.pending_card = None;
                self.note.clear();
            } else if since.elapsed() >= super::WAIT {
                self.pending_card = None;
                self.note = "未确认关联信息卡上屏，请核对当前节目。".into();
            }
        }
    }
}

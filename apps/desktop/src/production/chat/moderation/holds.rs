//! Only a fresh local selection may release a held comment. No provider
//! request or worker command is generated here.
use super::{Desk, Source, Value, connection, egui, now};
use crate::production::chat::rehearsal::label;

#[derive(PartialEq, Eq)]
pub(in crate::production::chat) struct Ticket {
    serial: u64,
    epoch: u64,
    link: i64,
    session: String,
    release: bool,
}
const STALE: &str = "评论或连接已变化，请重新核对暂存列表。";

impl Desk {
    pub(in crate::production::chat) fn hold_summary(&self, ui: &mut egui::Ui) {
        for (&target, src) in &self.sources {
            let hold = &src.inbox.hold;
            if src.connected()
                && (hold.all
                    || !hold.terms.is_empty()
                    || !hold.rows.is_empty()
                    || hold.overflow > 0)
            {
                let mode = if hold.all {
                    "全部暂存"
                } else if !hold.terms.is_empty() {
                    "按词暂存"
                } else {
                    "暂存已关闭"
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{} · {mode} · {} 条待核对",
                        label(target),
                        hold.rows.len()
                    ));
                    if hold.overflow > 0 {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!("暂存区满，累计略过 {} 条", hold.overflow),
                        );
                    }
                });
            }
        }
    }
}

impl Source {
    fn ticket(&self, s: &Value, serial: u64, release: bool) -> Option<Ticket> {
        if !self.connected()
            || !self.reading
            || s["source"] != "publishing"
            || !self.inbox.held(serial, now())
        {
            return None;
        }
        Some(Ticket {
            serial,
            epoch: self.poll_epoch,
            link: connection(s, self.target)?,
            session: s["session_id"].as_str()?.to_owned(),
            release,
        })
    }

    pub(in crate::production::chat) fn review_held(
        &mut self,
        s: &Value,
        serial: u64,
        release: bool,
    ) {
        let next = self.ticket(s, serial, release);
        self.inbox.hold.note = if next.is_some() { "" } else { STALE };
        self.inbox.hold.review = next;
    }
    pub(super) fn refresh_hold(&mut self, s: &Value, stopping: bool) {
        if self
            .inbox
            .hold
            .review
            .as_ref()
            .is_some_and(|r| stopping || self.ticket(s, r.serial, r.release).as_ref() != Some(r))
        {
            self.inbox.hold.review = None;
            self.inbox.hold.note = STALE;
        }
    }
    pub(in crate::production::chat) fn confirm_held(
        &mut self,
        s: &Value,
    ) -> Result<(), &'static str> {
        let request = self.inbox.hold.review.take().ok_or(STALE)?;
        if self.ticket(s, request.serial, request.release).as_ref() != Some(&request) {
            return Err(STALE);
        }
        self.inbox
            .decide_held(request.serial, request.release, now())
    }

    pub(super) fn hold_panel(&mut self, ui: &mut egui::Ui, s: &Value) -> bool {
        let mut review = None;
        let mut confirm = None;
        let mut back = false;
        let hold = &mut self.inbox.hold;
        let stamp = (s["session_id"].as_str(), self.target, self.poll_epoch);
        egui::CollapsingHeader::new("评论暂存")
            .id_salt(("comment-hold", stamp))
            .show(ui, |ui| {
                ui.strong(format!(
                    "{} · 暂存 {} / 40",
                    label(self.target),
                    hold.rows.len()
                ));
                if !hold.note.is_empty() {
                    ui.label(hold.note);
                }
                if let Some(ticket) = &hold.review {
                    if let Some(row) = hold.rows.iter().find(|row| row.serial == ticket.serial) {
                        ui.label(format!("{} · {}", row.author, row.text));
                        ui.push_id((stamp, ticket.serial, ticket.link, ticket.release), |ui| {
                            let button = if ticket.release {
                                ui.weak("仅移入待选区。上屏或播报仍需单独审核。");
                                "确认移入待选"
                            } else {
                                ui.weak("仅从本机移除，不能恢复。");
                                "确认略过暂存"
                            };
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(button).clicked() {
                                    confirm = Some(ticket.release);
                                }
                                back = ui.button("取消暂存操作").clicked();
                            });
                        });
                    }
                    return;
                }
                ui.weak("仅影响本路新评论。投票、已待选和已上屏的内容不变。断开评论源后清空。");
                ui.checkbox(&mut hold.all, "先暂存所有新评论");
                ui.add_enabled_ui(!hold.all, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut hold.draft)
                                .char_limit(33)
                                .desired_width(160.)
                                .hint_text("评论包含的词，最多 32 字"),
                        );
                        if ui.button("添加暂存词").clicked() {
                            hold.note = hold
                                .add()
                                .err()
                                .unwrap_or("已生效，清除规则不会放行已暂存的评论。");
                        }
                    });
                    ui.weak("命中任一词即暂存。忽略英文字母大小写，兼容全角英文和数字。");
                    let mut remove = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, term) in hold.terms.iter().enumerate() {
                            if ui.small_button(format!("移除 · {term}")).clicked() {
                                remove = Some(i);
                            }
                        }
                    });
                    if let Some(i) = remove {
                        hold.terms.remove(i);
                        hold.note = "已移除暂存词。";
                    }
                });
                if hold.rows.is_empty() {
                    return;
                }
                ui.weak("按原评论时间保留 10 分钟。暂存区满时略过新命中的评论。");
                egui::ScrollArea::vertical()
                    .id_salt(("held-rows", stamp))
                    .max_height(200.)
                    .show(ui, |ui| {
                        for row in &hold.rows {
                            ui.push_id(row.serial, |ui| {
                                ui.label(format!("{} · {}", row.author, row.text));
                                ui.horizontal_wrapped(|ui| {
                                    if ui.button("移入待选…").clicked() {
                                        review = Some((row.serial, true));
                                    }
                                    if ui.button("略过暂存…").clicked() {
                                        review = Some((row.serial, false));
                                    }
                                });
                            });
                        }
                    });
            });
        if back {
            hold.review = None;
        } else if let Some(release) = confirm {
            let outcome = self.confirm_held(s);
            self.inbox.hold.note = outcome.err().unwrap_or(if release {
                "已移入待选，尚未上屏或播报。"
            } else {
                "已略过。"
            });
        } else if let Some((serial, release)) = review {
            self.review_held(s, serial, release);
        }
        back || confirm.is_some() || review.is_some()
    }
}

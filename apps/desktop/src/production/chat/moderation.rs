//! Operator-only controls shared by independent and Windows room desks.
//! Bind confirmation to the original row, source epoch and live connection.
mod holds;
use super::{Desk, RowId, Source, Value, connection, egui, now};
pub(super) use holds::Ticket;

#[derive(PartialEq, Eq)]
pub(super) struct Review {
    row: RowId,
    epoch: u64,
    session: Option<String>,
    link: i64,
    selection: Option<u64>,
}

const CHANGED: &str = "评论、来源或推流连接已变化，请重新核对。";

impl Desk {
    fn mute_candidate(&self, row: RowId, s: &Value) -> Option<Review> {
        let src = self.sources.get(&row.target)?;
        if !src.connected() {
            return None;
        }
        let (_, _, selection) = src.inbox.mute_impact(row.serial, now())?;
        Some(Review {
            row,
            epoch: src.poll_epoch,
            session: s["session_id"].as_str().map(str::to_owned),
            link: connection(s, row.target)?,
            selection,
        })
    }
    pub(super) fn begin_mute(&mut self, row: RowId, s: &Value) {
        self.mute_review = self.mute_candidate(row, s);
        if self.mute_review.is_none() {
            self.note = CHANGED.into();
        }
    }
    pub(super) fn refresh_mute(&mut self, s: &Value, stopping: bool) {
        for src in self.sources.values_mut() {
            src.refresh_hold(s, stopping);
        }
        if self
            .mute_review
            .as_ref()
            .is_some_and(|r| stopping || self.mute_candidate(r.row, s).as_ref() != Some(r))
        {
            self.mute_review = None;
            self.note = CHANGED.into();
        }
    }
    pub(super) fn confirm_mute(&mut self, s: &Value) -> Result<(), &'static str> {
        let review = self.mute_review.take().ok_or(CHANGED)?;
        let row = review.row;
        if self.mute_candidate(row, s) != Some(review) {
            return Err(CHANGED);
        }
        let src = self.sources.get_mut(&row.target).ok_or(CHANGED)?;
        let number = src.inbox.mute(row.serial, now())?;
        self.focused = row.target;
        self.page = 0;
        self.refresh_answer(s);
        self.refresh_picker(s, false);
        self.note = format!(
            "{} · 本地屏蔽 #{number}。解除后只接收新评论。",
            super::rehearsal::label(row.target)
        );
        Ok(())
    }

    fn selected_viewer(&self, s: &Value) -> Option<RowId> {
        let cue = &s["cue"];
        let comment = &cue["comment"];
        if !self.reviewable(cue)
            || matches!(
                cue["state"].as_str(),
                Some("finished" | "failed" | "expired" | "rejected" | "cancelled")
            )
        {
            return None;
        }
        let target = comment["target"].as_u64()? as usize;
        let serial = self
            .sources
            .get(&target)?
            .inbox
            .selected_serial(comment["number"].as_u64()?)?;
        let row = RowId { target, serial };
        let live = self.mute_candidate(row, s)?;
        (comment["connection"] == live.link).then_some(row)
    }

    pub(super) fn moderate(&mut self, ui: &mut egui::Ui, s: &Value) -> bool {
        self.refresh_mute(s, false);
        if self.mute_review.is_none()
            && let Some(source) = self.sources.get_mut(&self.focused)
            && source.connected()
            && source.hold_panel(ui, s)
        {
            self.page = 0;
            ui.ctx().request_repaint();
            return true;
        }
        if self.mute_review.is_none()
            && let Some(row) = self.selected_viewer(s)
            && ui
                .push_id(("mute-answer", row.target, row.serial), |ui| {
                    ui.button(format!("屏蔽选答 #{} 的观众…", self.number))
                        .clicked()
                })
                .inner
        {
            self.begin_mute(row, s);
        }
        let Some(review) = &self.mute_review else {
            return false;
        };
        let row = review.row;
        let inbox = &self.sources[&row.target].inbox;
        let Some((pending, ranked, selection)) = inbox.mute_impact(row.serial, now()) else {
            self.mute_review = None;
            self.note = CHANGED.into();
            return true;
        };
        let held = inbox.held_for(row.serial, now());
        let mut confirm = false;
        let mut cancel = false;
        ui.push_id(("mute-review",row.target,row.serial,review.epoch,review.link),|ui|{
            ui.group(|ui|{
                ui.strong(format!("{} · 仅在本机屏蔽此观众？",super::rehearsal::label(row.target)));
                if let Some(r)=inbox.pending.iter().find(|r|r.serial==row.serial){
                    ui.label(format!("{} · {}",r.author,r.text));
                }
                ui.label(format!("移除 {pending} 条待选评论，含 {ranked} 条候选。关联的评论卡将请求撤下。"));
                if held>0{ui.label(format!("同时移除 {held} 条暂存评论。"));}
                if let Some(n)=selection{
                    ui.colored_label(ui.visuals().warn_fg_color,format!("如选答 #{n} 仍在处理，将请求取消。已经发出的音画无法收回。"));
                }
                ui.weak("按当前聊天室的账号识别。平台发言和投票不受影响。断开评论源或移交后台后解除。");
                ui.horizontal_wrapped(|ui|{
                    confirm=ui.button("确认本地屏蔽").clicked();
                    cancel=ui.button("取消屏蔽操作").clicked()||ui.input(|i|i.key_pressed(egui::Key::Escape));
                });
            });
        });
        if cancel {
            self.mute_review = None;
        } else if confirm {
            if let Err(e) = self.confirm_mute(s) {
                self.note = e.into();
            }
            // The normal poll path sends and retries scoped withdrawals.
            ui.ctx().request_repaint();
        }
        true
    }
}

impl Source {
    pub(super) fn muted_viewers(&mut self, ui: &mut egui::Ui) {
        let entries = self.inbox.mutes();
        if entries.is_empty() {
            return;
        }
        egui::CollapsingHeader::new(format!("本地屏蔽 · {} 个账号", entries.len()))
            .id_salt(("local-mutes", self.poll_epoch))
            .show(ui, |ui| {
                ui.weak("按屏蔽时间倒序。仅保留本地编号，不保存昵称或原文。解除不会恢复旧评论。");
                egui::ScrollArea::vertical()
                    .id_salt("muted-accounts")
                    .max_height(155.)
                    .show(ui, |ui| {
                        for entry in entries {
                            ui.push_id(entry.number, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if ui.button(format!("解除屏蔽 #{}", entry.number)).clicked()
                                    {
                                        self.inbox.unmute(entry.number);
                                        self.note = format!("已解除屏蔽 #{}。", entry.number);
                                    }
                                    ui.weak(format!(
                                        "{} 秒前 · 已拦截 {} 条",
                                        entry.since.elapsed().as_secs(),
                                        entry.filtered
                                    ));
                                });
                            });
                        }
                    });
            });
    }
}

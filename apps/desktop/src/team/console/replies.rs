//! Only the local edit buffer is mutable. On-air confirmation is always
//! bound to the immutable version received from the service.
#[cfg(test)]
mod tests;
use eframe::egui;
use orange_program::team::{
    AudienceFeed, AudienceOp,
    replies::{Draft, LIMIT, valid},
};

#[derive(Default)]
pub(super) struct Panel {
    edit: Option<Edit>,
    review: Option<i64>,
}
struct Edit {
    comment: i64,
    replaces: Option<i64>,
    text: String,
}

impl Panel {
    pub(super) fn sync(&mut self, feed: Option<&AudienceFeed>) {
        let Some((feed, desk)) = feed.and_then(|f| Some((f, f.replies.as_ref()?))) else {
            *self = Self::default();
            return;
        };
        let id = desk.draft.as_ref().map(|d| d.id);
        if self
            .edit
            .as_ref()
            .is_some_and(|e| e.replaces != id || !feed.pending.iter().any(|m| m.id == e.comment))
        {
            self.edit = None;
        }
        if self.review != id || !desk.can_approve {
            self.review = None;
        }
    }

    pub(super) fn choose(&mut self, ui: &mut egui::Ui, feed: &AudienceFeed, comment: i64) {
        if feed.replies.as_ref().is_some_and(|r| r.draft.is_none())
            && ui
                .add_enabled(self.edit.is_none(), egui::Button::new("人工拟答"))
                .clicked()
        {
            self.edit = Some(Edit {
                comment,
                replaces: None,
                text: String::new(),
            });
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, feed: &AudienceFeed) -> Option<AudienceOp> {
        self.sync(Some(feed));
        let shared = feed.replies.as_ref()?;
        let draft = shared.draft.as_ref();
        if self.edit.is_none() && draft.is_none() {
            ui.weak("人工拟答无需模型。提交后由有权限的成员核对并批准。");
            return None;
        }
        let comment = self
            .edit
            .as_ref()
            .map(|e| e.comment)
            .or_else(|| draft.map(|d| d.comment))?;
        let question = feed.pending.iter().find(|m| m.id == comment)?;
        ui.push_id(("team-reply", comment, draft.map(|d| d.id)), |ui| {
            ui.group(|ui| {
                ui.strong(format!("人工拟答 · 评论 #{comment}"));
                ui.label(&question.body);
                if let Some(e) = &mut self.edit {
                    ui.add(
                        egui::TextEdit::multiline(&mut e.text)
                            .desired_rows(3)
                            .char_limit(LIMIT)
                            .hint_text("输入准备让角色播出的内容"),
                    );
                    ui.weak("提交后团队中控可见。不要包含私人信息。");
                    let submit = ui
                        .add_enabled(valid(&e.text), egui::Button::new("提交团队审核"))
                        .clicked();
                    if submit {
                        return Some(AudienceOp::DraftReply {
                            comment: e.comment,
                            replaces: e.replaces,
                            text: e.text.trim().to_owned(),
                        });
                    }
                    if ui.small_button("取消编辑").clicked() {
                        self.edit = None;
                    }
                    return None;
                }
                self.review(ui, draft?, shared.can_approve)
            })
            .inner
        })
        .inner
    }
    fn review(&mut self, ui: &mut egui::Ui, d: &Draft, ready: bool) -> Option<AudienceOp> {
        ui.weak(format!(
            "待审稿 #{} · 成员 #{} · 剩余约 {} 秒",
            d.id, d.author, d.remaining_seconds
        ));
        ui.separator();
        ui.label(&d.text);
        if !ready {
            ui.weak("主持人正在处理其他指令，请等待当前播报或问答结束再批准。");
        }
        let submit = |approve| AudienceOp::ReviewReply {
            comment: d.comment,
            draft: d.id,
            approve,
        };
        ui.horizontal_wrapped(|ui| {
            if self.review == Some(d.id) {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "确认后将由本场角色播报以上答复。",
                );
                if ui.button("确认批准播报").clicked() {
                    self.review = None;
                    return Some(submit(true));
                }
                if ui.button("返回核对").clicked() {
                    self.review = None;
                }
            } else {
                if ui
                    .add_enabled(ready, egui::Button::new("核对并批准…"))
                    .clicked()
                {
                    self.review = Some(d.id);
                }
                if ui.button("修改待审稿").clicked() {
                    self.edit = Some(Edit {
                        comment: d.comment,
                        replaces: Some(d.id),
                        text: d.text.clone(),
                    });
                }
                if ui
                    .button("退回待审稿")
                    .on_hover_text("删除此稿，保留待选评论")
                    .clicked()
                {
                    return Some(submit(false));
                }
            }
            None
        })
        .inner
    }
}

pub(super) fn withdrawals(ui: &mut egui::Ui, feed: &AudienceFeed) -> Option<AudienceOp> {
    let mut action = None;
    let mut reported = false;
    for row in &feed.selected {
        if row.can_withdraw {
            ui.push_id(("withdraw-answer", row.comment, row.cue), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("评论 #{} · 指令 #{}", row.comment, row.cue));
                    if ui
                        .small_button("撤回这条选答")
                        .on_hover_text("只取消这条选答，不影响其他问题或节目单，不删除平台评论")
                        .clicked()
                    {
                        action = Some(AudienceOp::WithdrawAnswer {
                            comment: row.comment,
                            receipt: row.cue,
                        });
                    }
                });
            });
        } else if row.withdrawn && !reported {
            reported = true;
            let label = if let Some(stop) = row.silence {
                format!(
                    "节目端停声已确认 · {}",
                    crate::timecode::timestamp(stop.sample_48k / 48)
                )
            } else if row.state == "cancelled" {
                "已取消排队".to_owned()
            } else {
                "已撤回或来源已清除，尚无停声回执".to_owned()
            };
            ui.weak(format!(
                "评论 #{} · 指令 #{} · {label}",
                row.comment, row.cue
            ));
        }
    }
    action
}

pub(super) fn receipt(ui: &mut egui::Ui, feed: &AudienceFeed) {
    if let Some((selection, r)) = feed
        .selected
        .iter()
        .find_map(|s| Some((s, s.operator_reply.as_ref()?)))
    {
        let label = if r.finished {
            "节目端已完成"
        } else if selection.silence.is_some() {
            "撤回停声已确认"
        } else {
            match selection.state.as_str() {
                "queued" => "等待节点领取",
                "claimed" => "节点已领取",
                "accepted" => "已受理，尚未确认完成",
                "cancelled" => "已取消",
                "revoked" => "授权已变更",
                "expired" => "已过期",
                "rejected" => "节点未接受",
                _ => "未确认完成",
            }
        };
        ui.label(format!(
            "人工答复 #{} · 撰写 #{} · 审核 #{} · {label}",
            r.draft, r.author, r.reviewer
        ));
    }
}

//! Replay checks refer to one approved selection and one recording source.
//! A separate form keeps them out of live player status and connection totals.
use crate::viewing::Evidence;
use eframe::egui;
use orange_program::viewing::Receiver;
use orange_sessions::{
    ANSWER_PAGE_SIZE, Answer, Record,
    replay::{Finding, Key, Receipt, Reply, Request},
};

#[derive(Default)]
pub(super) struct Panel {
    draft: Option<Draft>,
}
struct Draft {
    key: Key,
    receiver: Option<Receiver>,
    previous: Option<i64>,
    picture: Option<bool>,
    reply: Option<Reply>,
    timecode: String,
    attachment: Evidence,
}

pub(super) enum Action {
    Page(u64),
    Save(Request),
}

use crate::timecode::{position, timestamp};

fn source(receiver: Receiver) -> &'static str {
    match receiver {
        Receiver::PlatformPlayer => "平台回放",
        Receiver::ControlledReceiver => "受控收流录像",
    }
}

fn result(reply: Reply) -> &'static str {
    match reply {
        Reply::Complete => "完整听到回答",
        Reply::Partial => "只听到部分回答",
        Reply::Missing => "没有听到回答",
    }
}

fn display(ui: &mut egui::Ui, item: &Receipt) {
    let f = &item.finding;
    let picture = if f.picture { "有画面" } else { "无画面" };
    let at = f
        .position_ms
        .map(|t| format!(" · 回放位置 {}", timestamp(t)))
        .unwrap_or_default();
    ui.label(format!(
        "{} · {picture} · {}{at}",
        source(f.receiver),
        result(f.reply)
    ));
    let old = item
        .previous
        .map(|n| format!(" · 更正记录 #{n}"))
        .unwrap_or_default();
    ui.weak(format!(
        "记录 #{} · {} UTC{old}",
        item.sequence, item.at_utc
    ));
    if let Some(hash) = &f.evidence_sha256 {
        ui.collapsing("查看本机证据摘要", |ui| {
            ui.monospace(hash);
        });
    }
}

impl Draft {
    fn new(key: Key) -> Self {
        Self {
            key,
            receiver: None,
            previous: None,
            picture: None,
            reply: None,
            timecode: String::new(),
            attachment: Evidence::default(),
        }
    }

    fn select(&mut self, answer: &Answer, receiver: Receiver) {
        if self.receiver == Some(receiver) {
            return;
        }
        // Don't carry a recording, decision or revision across receivers.
        *self = Self::new(self.key.clone());
        self.receiver = Some(receiver);
        let old = match receiver {
            Receiver::PlatformPlayer => &answer.platform_replay,
            Receiver::ControlledReceiver => &answer.controlled_replay,
        };
        self.previous = old.as_ref().map(|r| r.sequence);
    }

    fn show(&mut self, ui: &mut egui::Ui, answer: &Answer) -> Option<Request> {
        ui.strong(format!(
            "回看选答 #{} · {} · 原连接 #{}",
            self.key.number, self.key.destination, self.key.connection
        ));
        ui.weak("请实际观看并听取这条回答。开播状态或其他回答有声音均不能代替本次核对。");
        ui.horizontal_wrapped(|ui| {
            for receiver in [Receiver::PlatformPlayer, Receiver::ControlledReceiver] {
                if ui
                    .selectable_label(self.receiver == Some(receiver), source(receiver))
                    .clicked()
                {
                    self.select(answer, receiver);
                }
            }
        });
        let receiver = self.receiver?;
        if let Some(n) = self.previous {
            ui.weak(format!("保存后将更正记录 #{n}，原记录保留在诊断中。"));
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.picture, Some(true), "看到画面");
            ui.selectable_value(&mut self.picture, Some(false), "没有画面");
        });
        ui.horizontal_wrapped(|ui| {
            for reply in [Reply::Complete, Reply::Partial, Reply::Missing] {
                ui.selectable_value(&mut self.reply, Some(reply), result(reply));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("回放位置（可选）");
            ui.add(
                egui::TextEdit::singleline(&mut self.timecode)
                    .hint_text("00:00:00.000")
                    .char_limit(13)
                    .desired_width(126.),
            );
        });
        let at = position(&self.timecode);
        if at.is_err() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "请按 时:分:秒 或 时:分:秒.毫秒 填写",
            );
        }
        self.attachment.show(ui);
        let ready =
            self.picture.is_some() && self.reply.is_some() && at.is_ok() && self.attachment.ready();
        if ui
            .add_enabled(ready, egui::Button::new("保存回看结果"))
            .clicked()
        {
            let Ok(request_id) = crate::production::nonce() else {
                self.attachment.error = "无法生成记录编号".into();
                return None;
            };
            return Some(Request {
                key: self.key.clone(),
                request_id,
                previous: self.previous,
                finding: Finding {
                    receiver,
                    picture: self.picture?,
                    reply: self.reply?,
                    position_ms: at.ok()?,
                    evidence_sha256: self.attachment.evidence.clone(),
                },
            });
        }
        None
    }
}

fn answer_status(state: &str) -> &'static str {
    match state {
        "cancelled" => "已取消",
        "expired" => "超时",
        "rejected" => "已丢弃",
        "failed" => "失败",
        "finished" => "本机播报完成",
        "speaking" => "最近记录为播报中",
        "awaiting_review" => "等待审核",
        "approved" => "已批准",
        "synthesizing" => "最近记录为合成中",
        _ => "等待模型回答",
    }
}

impl Panel {
    fn row(&mut self, ui: &mut egui::Ui, a: &Answer, room: i64, id: &str, closed: bool) {
        let approval = if a.approved_ms.is_some() {
            "已记录批准"
        } else {
            "未记录批准"
        };
        use orange_sessions::DraftRecovery;
        let method = match a.recovery {
            Some(DraftRecovery::Operator) => "生成中转人工拟答",
            Some(DraftRecovery::ModelError) => "模型故障转人工拟答",
            None if a.manual => "人工拟答",
            None => "模型拟答",
        };
        ui.separator();
        ui.label(format!(
            "选答 #{} · {} · 连接 #{} · 问答 #{} · {method} · {approval} · {}",
            a.number,
            a.destination,
            a.connection,
            a.generation,
            answer_status(&a.state)
        ));
        if let Some(t) = a.programme {
            let from = timestamp(t.start_sample_48k as u64 / 48);
            let to = timestamp((t.start_sample_48k + t.samples) as u64 / 48);
            ui.weak(format!("节目时间 {from} 至 {to} · 回放文件的起点可能不同"));
        }
        if a.state != "finished" || a.approved_ms.is_none() {
            return;
        }
        if a.loopback != Some(false) {
            ui.weak("回环或地址类型未知，回看只作本地核对。");
        }
        for item in [&a.platform_replay, &a.controlled_replay]
            .into_iter()
            .flatten()
        {
            ui.push_id(item.sequence, |ui| display(ui, item));
        }
        if closed && self.draft.is_none() && ui.button("登记回答回看").clicked() {
            self.draft = Some(Draft::new(Key {
                room,
                session: id.to_owned(),
                number: a.number,
                destination: a.destination.clone(),
                generation: a.generation,
                connection: a.connection,
            }));
        }
    }

    fn list(
        &mut self,
        ui: &mut egui::Ui,
        r: &Record,
        room: i64,
        id: &str,
        closed: bool,
    ) -> Option<Action> {
        let s = &r.replay_summary;
        ui.label(format!(
            "已批准并完成 {} · 平台回看 {} · 有画面且完整听到 {} · 受控收流回看 {}",
            s.completed_approved,
            s.platform_reviewed,
            s.platform_picture_and_full_reply,
            s.controlled_reviewed
        ));
        ui.weak("每种来源分别取最新一次人工记录。回环或地址类型未知的目标不计入平台统计。回看不改变直播核验。");
        if !closed {
            ui.weak("本场结束后刷新，可登记每条已批准并完成的回答。");
        }
        if let Some(draft) = &mut self.draft {
            let k = &draft.key;
            let item = r.answers.iter().find(|a| {
                k.room == room
                    && k.session == id
                    && k.number == a.number
                    && k.generation == a.generation
                    && k.destination == a.destination
                    && k.connection == a.connection
                    && closed
                    && a.approved_ms.is_some()
                    && a.state == "finished"
            });
            if let Some(a) = item {
                if let Some(request) = draft.show(ui, a) {
                    return Some(Action::Save(request));
                }
                if ui.button("取消回看记录").clicked() {
                    self.draft = None;
                }
                return None;
            }
            self.draft = None;
        }
        let page = r.answer_page;
        let pages = s.selections.div_ceil(ANSWER_PAGE_SIZE);
        let mut action = None;
        if pages > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("第 {} / {pages} 页", page + 1));
                if ui
                    .add_enabled(page > 0, egui::Button::new("较新选答"))
                    .clicked()
                {
                    action = Some(Action::Page(page.saturating_sub(1)));
                }
                if ui
                    .add_enabled(page + 1 < pages, egui::Button::new("更早选答"))
                    .clicked()
                {
                    action = Some(Action::Page(page + 1));
                }
            });
        }
        egui::ScrollArea::vertical()
            .id_salt(("comment-history", page))
            .max_height(300.)
            .show(ui, |ui| {
                for a in &r.answers {
                    ui.push_id(a.generation, |ui| {
                        self.row(ui, a, room, id, closed);
                        if !a.picked_slots.is_empty() {
                            ui.collapsing(
                                format!("本条选答指定的资料 · {} 条", a.picked_slots.len()),
                                |ui| {
                                    for &slot in &a.picked_slots {
                                        if let Some(c) = r
                                            .rundown
                                            .materials
                                            .cards
                                            .get(usize::from(slot))
                                            .filter(|c| c.approved)
                                        {
                                            ui.strong(format!(
                                                "{} · {} · {}",
                                                c.kind.label(),
                                                c.code,
                                                c.title
                                            ));
                                            ui.label(&c.facts);
                                        } else {
                                            ui.weak("没有找到本场对应的已审核资料");
                                        }
                                    }
                                    ui.weak("这些是本场选答时指定的资料，实际播报内容请核对录像。");
                                },
                            );
                        }
                    });
                }
            });
        action
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        r: &Record,
        room: i64,
        id: &str,
        closed: bool,
    ) -> Option<Action> {
        let total = r.replay_summary.selections;
        if total == 0 {
            return None;
        }
        egui::CollapsingHeader::new(format!("评论选答与回看 · 共 {total} 条"))
            .id_salt(("answer-replays", id))
            .show(ui, |ui| self.list(ui, r, room, id, closed))
            .body_returned
            .flatten()
    }
}

#[cfg(test)]
mod tests;

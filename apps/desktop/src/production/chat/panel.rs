//! Per-target connection controls and a single, locally ordered moderation view.
use super::*;

const PAGE: usize = 80;

#[derive(Clone, Copy)]
pub(crate) struct Presenter<'a> {
    pub revision: Option<u64>,
    pub warmed: Option<(&'a str, std::time::Duration)>,
}

impl Desk {
    /// Keep watched destinations visible even with the inbox collapsed.
    pub(crate) fn status_summary(&mut self, ui: &mut egui::Ui) {
        for source in self.sources.values_mut() {
            if source.feed.is_none() && !source.watch_stopped {
                continue;
            }
            ui.push_id(("platform-watch", source.target), |ui| {
                let title = format!("目标 {} · {}", source.target, source.platform.name());
                if let Some(feed) = &mut source.feed {
                    feed.check.summary(ui, &title);
                } else if source.watch_stopped {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!("{title} · 巡检已停止 · {}", source.status),
                        );
                        if ui.small_button("知道了").clicked() {
                            source.watch_stopped = false;
                        }
                    });
                }
            });
        }
    }

    pub(in crate::production) fn show(
        &mut self,
        ui: &mut egui::Ui,
        s: &Value,
        run: &Run,
        speaker: Option<&Live>,
    ) {
        let presenter = speaker.map(|host| Presenter {
            revision: host.selection_revision(s),
            warmed: host.last_warm(),
        });
        self.show_with(ui, s, presenter, |cmd| run.try_command(cmd));
    }
    pub(crate) fn show_with(
        &mut self,
        ui: &mut egui::Ui,
        s: &Value,
        speaker: Option<Presenter<'_>>,
        send: impl FnOnce(Value) -> bool,
    ) {
        if self.sources.is_empty() {
            return;
        }
        let active = self.sources.values().filter(|v| v.feed.is_some()).count();
        let count = self
            .sources
            .values()
            .map(|v| v.inbox.pending.len())
            .sum::<usize>();
        let practice = self.sources.contains_key(&0);
        self.hold_summary(ui);
        answer_watch::show(ui, &s["comment_watch"]);
        let label = if practice {
            format!("模拟评论排练 · {count} 条待选")
        } else {
            format!("观众评论 · {count} 条待选 · {active} 路已连接或授权中")
        };
        egui::CollapsingHeader::new(label)
            .id_salt("studio-chat")
            .show(ui, |ui| {
                if practice {
                    self.practice_controls(ui, s);
                } else {
                    self.connections(ui, s);
                }
                if !self.note.is_empty() {
                    ui.label(&self.note);
                }
                if !self.sources.values().any(|v| v.connected()) {
                    return;
                }
                if let Some(host) = speaker {
                    if let Some(cmd) = self.take_draft(s) {
                        ui.label(format!("选答 #{} 正在生成。转人工后将放弃模型回答，审核时间不重置。",self.number));
                        if ui.button("停止生成，转人工拟答").clicked() {
                            self.note = if send(cmd) {
                                "已请求停止生成，请在主持区核对本条选答。"
                            } else {
                                "暂时无法转人工，请核对连接与选答状态。"
                            }.into();
                            return;
                        }
                    }
                    if let Some((name, age)) = host.warmed {
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(format!(
                                "{} 秒前预热过 {name}，服务可能已卸载模型。",
                                age.as_secs()
                            ));
                            if self.model.trim() != name && ui.button("选用该模型").clicked() {
                                self.model = name.to_owned();
                            }
                        });
                    } else {
                        ui.weak("首次载入模型可能导致回答超时。可先在问答区预热。");
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.model)
                            .char_limit(256)
                            .hint_text("选答用的本地 Ollama 模型名称"),
                    );
                    ui.weak("「生成待审回答」会将选中的问题交给本机模型。评论回答必须先审核，未批准不会播出。");
                    if s["manual_answer_version"] == 1 {
                        ui.weak("选择「人工拟答」后，在主持区写答复或选择已审核话术，无需模型。");
                    }
                } else {
                    ui.weak(if s["card"].is_object() {
                        "无需虚拟主持即可挑选评论，编辑并核对后上屏。"
                    } else {
                        "本场未启用虚拟主持，可查看和略过评论。"
                    });
                }

                if self.moderate(ui, s) {
                    return;
                }
                if self.picking.is_some() {
                    let revision = speaker.and_then(|v| v.revision);
                    self.picker_ui(ui, s, revision, send);
                    return;
                }
                if let Some((id, pick)) = self.audience(ui, s, speaker) {
                    match pick {
                        AudienceAction::Sources => {
                            if let Err(e) = self.open_picker(id, s) {
                                self.note = e.into();
                            }
                        }
                        AudienceAction::Manual => {
                            if let Some(rev) = speaker.and_then(|v| v.revision)
                                && let Err(e) = self.select_answer(id, s, rev, AnswerMode::Operator, send)
                            {
                                self.note = e.into();
                            }
                        }
                        AudienceAction::Answer => {
                            if let Some(rev) = speaker.and_then(|v|v.revision)
                                && let Err(e) = self.submit(id, s, rev, send)
                            {
                                self.note = e.into();
                            }
                        }
                        AudienceAction::ReplyCard => {
                            if let Err(e) = self.cards.reply(&self.sources, s, id) {
                                self.note = e.into();
                            }
                        }
                        AudienceAction::Card => {
                            if let Err(e) = self.cards.select(&self.sources, s, id) {
                                self.note = e.into();
                            }
                        }
                        AudienceAction::Mute => self.begin_mute(id, s),
                        AudienceAction::Skip => self.skip(id),
                    }
                }
            });
    }

    pub(super) fn connections(&mut self, ui: &mut egui::Ui, s: &Value) {
        let mut other_rooms = vec![];
        if self.sources.len() > 1 {
            ui.weak("选择要管理的目标。切换目标时，其他聊天室继续接收评论。");
            ui.horizontal_wrapped(|ui| {
                for (&target, src) in &self.sources {
                    let label = format!(
                        "目标 {target} · {} · {} ({})",
                        src.platform.name(),
                        src.status,
                        src.inbox.pending.len()
                    );
                    if ui
                        .selectable_value(&mut self.focused, target, label)
                        .changed()
                        && self.only_focused
                    {
                        self.topics.reset_filter();
                        self.page = 0;
                    }
                }
            });
            other_rooms.extend(
                self.sources
                    .values()
                    .filter(|src| src.target != self.focused && src.feed.is_some())
                    .map(|src| (src.platform, src.room())),
            );
            if !other_rooms.is_empty() && ui.button("断开全部评论源").clicked() {
                self.disconnect_all();
                return;
            }
        }
        let single = self.sources.len() == 1;
        let Some(source) = self.sources.get_mut(&self.focused) else {
            return;
        };
        ui.push_id(("studio-room", self.focused), |ui| {
            if single {
                ui.label(format!(
                    "目标 {} · {} · {}",
                    source.target,
                    source.platform.name(),
                    source.status
                ));
            }
            source.source(ui, s, &other_rooms);
            source.muted_viewers(ui);
            let link = source.status_link(s);
            if let Some(feed) = &mut source.feed {
                if source.last.is_some() || source.waiting_for_chat {
                    feed.check.show(ui, link);
                }
                ui.checkbox(
                    &mut source.inbox.pace.enabled,
                    "同一账号每 10 秒最多收 3 条待选评论",
                );
                if source.inbox.pace.limited > 0 {
                    ui.weak(format!(
                        "此路因限频过滤 {} 条 · 投票和撤回不受影响",
                        source.inbox.pace.limited
                    ));
                }
                let age = source
                    .last
                    .map(|t| format!("{} 秒前更新", t.elapsed().as_secs()))
                    .unwrap_or_else(|| "等待首批评论".into());
                ui.weak(format!(
                    "{age} · 收到 {} 条 · 过滤或移除 {} 条 · 读取中断 {} 次 · 请求撤回 {} 次",
                    source.inbox.accepted,
                    source.inbox.discarded,
                    source.inbox.gaps,
                    source.withdrawals
                ));
            }
            if !source.note.is_empty() {
                ui.label(&source.note);
            }
        });
    }

    // Ranks live on the original rows. Removing a message, disconnecting
    // a feed or clearing a room cannot strand its text in a second queue.
    pub(super) fn shortlist(&self) -> Vec<RowId> {
        let mut refs = Vec::new();
        for (&target, source) in &self.sources {
            for row in &source.inbox.pending {
                if let Some(rank) = row.priority {
                    refs.push((
                        rank,
                        RowId {
                            target,
                            serial: row.serial,
                        },
                    ));
                }
            }
        }
        refs.sort_unstable_by_key(|(rank, _)| *rank);
        refs.into_iter().map(|(_, id)| id).collect()
    }

    pub(super) fn reorder(
        &mut self,
        id: RowId,
        change: orange_program::team::shortlist::Change,
    ) -> bool {
        let Some(source) = self.sources.get(&id.target) else {
            return false;
        };
        if !source.connected()
            || !source
                .inbox
                .pending
                .iter()
                .any(|row| row.serial == id.serial)
            || !source.inbox.available(id.serial, now())
        {
            return false;
        }
        let mut order = self.shortlist();
        if !change.apply(&mut order, id) {
            return false;
        }
        for (&target, source) in &mut self.sources {
            for row in &mut source.inbox.pending {
                let key = RowId {
                    target,
                    serial: row.serial,
                };
                row.priority = order.iter().position(|v| *v == key);
            }
        }
        self.page = 0;
        true
    }

    pub(super) fn rows(&self) -> Vec<(RowId, &inbox::Row)> {
        let filter = self.filter.trim().to_lowercase();
        let mut rows = Vec::new();
        for (&target, src) in &self.sources {
            if self.only_focused && self.focused != target {
                continue;
            }
            for row in &src.inbox.pending {
                if self.only_shortlist && row.priority.is_none() {
                    continue;
                }
                if filter.is_empty()
                    || row.text.to_lowercase().contains(&filter)
                    || row.author.to_lowercase().contains(&filter)
                {
                    rows.push((
                        RowId {
                            target,
                            serial: row.serial,
                        },
                        row,
                    ));
                }
            }
        }
        rows.sort_by_key(|(id, row)| {
            (
                row.priority.unwrap_or(usize::MAX),
                row.received,
                id.target,
                id.serial,
            )
        });
        rows
    }

    pub(super) fn audience(
        &mut self,
        ui: &mut egui::Ui,
        s: &Value,
        speaker: Option<Presenter<'_>>,
    ) -> Option<(RowId, AudienceAction)> {
        ui.horizontal_wrapped(|ui| {
            if self.sources.len() > 1
                && ui
                    .checkbox(&mut self.only_focused, format!("只看目标 {}", self.focused))
                    .changed()
            {
                self.page = 0;
                self.topics.reset_filter();
            }
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .char_limit(256)
                        .hint_text("按昵称或正文筛选"),
                )
                .changed()
            {
                self.page = 0;
                self.topics.reset_filter();
            }
        });
        let mut edit = None;
        let order = self.shortlist();
        if crate::shortlist::filter(ui, &mut self.only_shortlist, order.len(), false) {
            self.page = 0;
            self.topics.reset_filter();
        }
        if self.topics.toggle(ui) {
            self.page = 0;
        }
        let filtered = self.topics.enabled || self.only_focused || !self.filter.trim().is_empty();
        let ready = speaker.is_some_and(|v| v.revision.is_some()) && !self.busy();
        let model = !self.model.trim().is_empty() && self.model.trim().len() <= 256;
        let mut page = self.page;
        let mut topics = self.topics;
        let mut rows = self.rows();
        if topics.enabled {
            let groups = inbox::topics(&rows, &self.sources, now());
            if self.sources.len() > 1 && !self.only_focused {
                ui.weak("各目标分别统计账号，跨平台不合并。");
            }
            let Some(ids) = topics.show(ui, &groups, |(id, _)| {
                rows.iter().find(|r| r.0 == id).map(|r| r.1.text.as_str())
            }) else {
                self.topics = topics;
                self.page = 0;
                return None;
            };
            rows.retain(|(id, _)| ids.contains(&(*id, self.sources[&id.target].poll_epoch)));
        }
        if self.only_shortlist && rows.is_empty() {
            ui.weak("当前没有符合条件的候选评论。取消「只看候选」可以查看其他评论。");
        }
        let pages = rows.len().div_ceil(PAGE);
        page = page.min(pages.saturating_sub(1));
        if pages > 1 {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(page > 0, egui::Button::new("上一页"))
                    .clicked()
                {
                    page -= 1;
                }
                ui.weak(format!("第 {} / {pages} 页 · {} 条", page + 1, rows.len()));
                if ui
                    .add_enabled(page + 1 < pages, egui::Button::new("下一页"))
                    .clicked()
                {
                    page += 1;
                }
            });
        }
        let mut action = None;
        let time = now();
        egui::ScrollArea::vertical()
            .max_height(260.)
            .id_salt((
                "studio-audience",
                topics.opened,
                self.only_shortlist,
                self.only_focused.then_some(self.focused),
                page,
            ))
            .show(ui, |ui| {
                for &(id, row) in rows.iter().skip(page * PAGE).take(PAGE) {
                    let source = &self.sources[&id.target];
                    let can = ready && source.connected() && connection(s, id.target).is_some();
                    ui.push_id((id.target, id.serial, source.poll_epoch), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if id.target == 0 {
                                ui.weak("模拟评论");
                            } else {
                                ui.weak(format!("目标 {} · {}", id.target, source.platform.name()));
                            }
                            ui.strong(&row.author);
                            ui.weak(format!("{} 秒前", (time - row.at).max(0)));
                            if speaker.is_some()
                                && s["manual_answer_version"] == 1
                                && ui.add_enabled(can, egui::Button::new("人工拟答")).clicked()
                            {
                                action = Some((id, AudienceAction::Manual));
                            }
                            if ui
                                .add_enabled(can && model, egui::Button::new("生成待审回答"))
                                .clicked()
                            {
                                action = Some((id, AudienceAction::Answer));
                            }
                            if speaker.is_some()
                                && s["answer_sources_version"] == 1
                                && !self.library.cards.is_empty()
                                && ui
                                    .add_enabled(can, egui::Button::new("指定资料…"))
                                    .clicked()
                            {
                                action = Some((id, AudienceAction::Sources));
                            }
                            if row.screen_reply {
                                ui.weak("已回复上屏").on_hover_text("本机已确认这条评论的答复曾进入节目。仍可再次回复或交给主持人。");
                            }
                            if s["card"]["reply_version"] == 1 && ui.add_enabled(
                                self.cards.can_draft(s) && source.connected() && connection(s, id.target).is_some(),
                                egui::Button::new("回复上屏"),
                            ).on_hover_text("写一张答复卡，原问题与昵称不会自动上屏。无需主持人或模型。").clicked() {
                                action = Some((id, AudienceAction::ReplyCard));
                            }
                            if s["card"].is_object()
                                && ui
                                    .add_enabled(
                                        self.cards.can_draft(s)
                                            && source.connected()
                                            && connection(s, id.target).is_some(),
                                        egui::Button::new("编辑上屏"),
                                    )
                                    .clicked()
                            {
                                action = Some((id, AudienceAction::Card));
                            }
                            if ui
                                .add_enabled(
                                    source.connected() && connection(s, id.target).is_some(),
                                    egui::Button::new("屏蔽此观众…"),
                                )
                                .clicked()
                            {
                                action = Some((id, AudienceAction::Mute));
                            }
                            if ui.button("略过").clicked() {
                                action = Some((id, AudienceAction::Skip));
                            }
                        });
                        ui.label(&row.text);
                        if let Some(change) = ui
                            .push_id((&order, self.only_shortlist, filtered), |ui| {
                                crate::shortlist::buttons(
                                    ui,
                                    order.iter().position(|&item| item == id),
                                    order.len(),
                                    filtered,
                                )
                            })
                            .inner
                        {
                            edit = Some((id, change));
                        }
                        ui.separator();
                    });
                }
            });
        self.page = page;
        if let Some((id, change)) = edit
            && !self.reorder(id, change)
        {
            self.note = "候选或评论已变化，请重新核对".into();
        }
        action
    }
}

impl Source {
    pub(super) fn source(
        &mut self,
        ui: &mut egui::Ui,
        s: &Value,
        other_rooms: &[(Platform, String)],
    ) {
        let name = format!("目标 {} · {}", self.target, self.platform.name());
        ui.horizontal_wrapped(|ui| {
            if self.feed.is_some() {
                let label = if self.platform == Platform::Twitch {
                    &self.login
                } else {
                    &self.video
                };
                ui.label(format!("{name} · {label}"));
                if ui.button("断开并清空评论").clicked() {
                    self.stop("已断开");
                    self.watch_stopped = false;
                }
                return;
            }
            let twitch = self.platform == Platform::Twitch;
            let (valid, title) = if twitch {
                ui.add(
                    egui::TextEdit::singleline(&mut self.client)
                        .hint_text("公开应用 Client ID")
                        .char_limit(64)
                        .desired_width(225.),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.login)
                        .hint_text("本人频道登录名")
                        .char_limit(25)
                        .desired_width(145.),
                );
                (
                    twitch::valid(&self.client, &self.login),
                    "获取 Twitch 授权码",
                )
            } else {
                ui.add(
                    egui::TextEdit::singleline(&mut self.video)
                        .hint_text("11 位视频编号")
                        .char_limit(11)
                        .desired_width(155.),
                );
                (
                    orange_youtube::valid_video(&self.video),
                    if cfg!(windows) {
                        "选择授权文件并连接"
                    } else {
                        "使用环境授权连接"
                    },
                )
            };
            let duplicate = valid && other_rooms.contains(&(self.platform, self.room()));
            if duplicate {
                ui.label("该聊天室已在另一目标连接");
            }
            let enabled = valid
                && !duplicate
                && connection(s, self.target).is_some()
                && !self.inbox.full
                && self.inbox.withdraw.is_none();
            if ui.add_enabled(enabled, egui::Button::new(title)).clicked() {
                self.note.clear();
                let result = if twitch {
                    twitch::start(self.client.clone(), self.login.clone(), ui.ctx().clone())
                } else {
                    collector::connect(self.video.clone(), ui.ctx().clone())
                };
                match result {
                    Ok(feed) => self.connect(feed),
                    Err(e) => self.status = e,
                }
            }
        });
        if let Some((code, expires)) = &self.code {
            let left = expires
                .saturating_duration_since(tokio::time::Instant::now())
                .as_secs();
            ui.label("请用本人频道登录 Twitch，仅授权读取聊天。授权码只在官方网页输入，直播中请勿共享此窗口。");
            ui.horizontal_wrapped(|ui| {
                ui.hyperlink_to("打开 Twitch 激活页", "https://www.twitch.tv/activate");
                let reveal = ui.button("按住查看授权码");
                if left > 0 && reveal.is_pointer_button_down_on() {
                    ui.strong(code);
                }
                ui.label(format!("剩余 {left} 秒"));
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        } else if self.feed.is_none() {
            if self.platform == Platform::Twitch {
                ui.weak("填写 Twitch 公开客户端的 Client ID 和本人频道登录名。请勿输入密钥。只读本频道新评论，不补读断线消息。");
            }
            ui.weak("请先确认目标正在发送，并核对频道与推流目标。");
        }
    }
}

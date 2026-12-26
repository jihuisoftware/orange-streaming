//! Live-only operator inbox. Disconnect on session end, clear on revocation,
//! and never include message text in a draft, scene bundle or journal.
mod collector;
mod inbox;
mod status;
mod twitch;
use twitch::Notice;
#[cfg(test)]
mod tests;
use super::{Destination, Platform, host::Live, nonce, worker::Run};
use collector::{Feed, Update};
use eframe::egui;
use inbox::Inbox;
use serde_json::{Value, json};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
pub(super) struct Desk {
    start: i64,
    video: String,
    client: String,
    login: String,
    code: Option<(String, tokio::time::Instant)>,
    cleared: i64,
    target: usize,
    feed: Option<Feed>,
    waiting_for_chat: bool,
    inbox: Inbox,
    filter: String,
    status: &'static str,
    last: Option<Instant>,
    number: u64,
    pending: Option<Instant>,
    model: String,
    note: String,
}
impl Default for Desk {
    fn default() -> Self {
        Self {
            start: now(),
            video: String::new(),
            client: String::new(),
            login: String::new(),
            code: None,
            cleared: 0,
            target: 0,
            feed: None,
            waiting_for_chat: false,
            inbox: Inbox::default(),
            filter: String::new(),
            status: "未连接",
            last: None,
            number: 0,
            pending: None,
            model: String::new(),
            note: String::new(),
        }
    }
}
fn destination(snapshot: &Value, number: usize) -> Option<&Value> {
    let id = format!("target-{number}");
    snapshot["destinations"]
        .as_array()?
        .iter()
        .find(|d| d["destination"] == id)
}
fn connection(snapshot: &Value, number: usize) -> Option<i64> {
    super::watch::connection(destination(snapshot, number)?)
}
impl Desk {
    pub(super) fn resumed(number: u64) -> Self {
        Self {
            number,
            ..Default::default()
        }
    }
    pub(super) fn release(&mut self, run: &Run) -> Result<(), &'static str> {
        self.stop("已断开");
        if self.inbox.withdraw {
            if !run.try_command(json!({"command":"withdraw_comment","number":self.number})) {
                return Err("请等待上一条评论处理完成再试");
            }
            self.inbox.withdraw = false;
        }
        Ok(())
    }
    fn stop(&mut self, message: &'static str) {
        self.feed = None;
        self.waiting_for_chat = false;
        self.code = None;
        self.status = message;
        self.inbox.clear();
        self.last = None;
        self.filter.clear();
        self.pending = None;
    }
    fn apply(&mut self, update: Update) {
        self.waiting_for_chat = matches!(&update, Update::Retry("awaiting_live_chat", _, _));
        match update {
            Update::Twitch(notice) => match notice {
                Notice::Code(code, expires) => {
                    self.code = Some((code, expires));
                    self.status = "等待 Twitch 授权";
                }
                Notice::Authorized => {
                    self.code = None;
                    self.status = "正在订阅 Twitch 评论";
                }
                Notice::Ready => {
                    self.status = "正在读取";
                    self.last = Some(Instant::now());
                }
                Notice::Event(event) => {
                    self.last = Some(Instant::now());
                    self.inbox
                        .apply(vec![event], self.start.max(self.cleared + 1), now());
                    if self.inbox.full {
                        self.stop("本场评论索引已满，已停止读取");
                    }
                }
                Notice::Clear(at) => {
                    if at > self.cleared {
                        self.cleared = at;
                        self.inbox.clear_through(at);
                        self.note = "Twitch 聊天室已清空".into();
                    }
                }
                Notice::Gap(seconds) => {
                    self.status = "Twitch 连接中断";
                    self.inbox.clear();
                    self.inbox.gaps += 1;
                    self.note = format!("已清空队列，{seconds} 秒后重连。断线期间评论无法补读。");
                }
            },
            Update::Page(page) => {
                self.inbox.apply(page.events, self.start, now());
                self.last = Some(Instant::now());
                self.status = "正在读取";
                if page.ended {
                    self.stop("该场聊天已结束");
                }
                if self.inbox.full {
                    self.stop("本场评论索引已满，已停止读取");
                }
            }
            Update::Retry(reason, ms, reset) => {
                self.status = collector::explanation(reason);
                self.inbox.gaps += u64::from(reset);
                self.note = format!("将在至少 {} 秒后重试", ms.div_ceil(1000));
            }
            Update::Stop(reason) => self.stop(reason),
        }
    }
    pub(super) fn tick(&mut self, s: &Value, run: &Run) {
        if let Some(feed) = &mut self.feed {
            feed.check.tick(connection(s, self.target));
        }
        if self.feed.is_some()
            && (run.stopping() || destination(s, self.target).is_none_or(|d| d["enabled"] == false))
        {
            self.stop("对应推流已停用");
        }
        self.inbox.expire(now());
        for _ in 0..64 {
            let Some(feed) = &mut self.feed else {
                break;
            };
            match feed.try_recv() {
                Ok(update) => {
                    self.note.clear();
                    self.apply(update);
                }
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                Err(_) => {
                    self.stop("评论采集已退出");
                    break;
                }
            }
        }
        if self.inbox.withdraw
            && run.try_command(json!({"command":"withdraw_comment","number":self.number}))
        {
            self.inbox.withdraw = false;
            self.pending = None;
            self.note = "已请求取消撤回或失效评论的回答".into();
        }
        if let Some(sent) = self.pending {
            if s["cue"]["comment"]["number"] == self.number {
                self.pending = None;
                self.note = format!("选答 #{} 已受理，回答需人工审核", self.number);
            } else if sent.elapsed().as_secs() >= 5 {
                self.pending = None;
                self.note = "未确认本次选答，请核对主持状态与连接".into();
            }
        }
    }
    fn pick(&mut self, i: usize, s: &Value, run: &Run, speaker: &Live) -> Result<(), &'static str> {
        let connection = connection(s, self.target).ok_or("推流连接未就绪")?;
        let revision = speaker
            .selection_revision(s)
            .ok_or("请等待主持角色和问答通路就绪")?;
        if self.pending.is_some() || self.inbox.withdraw || self.feed.is_none() {
            return Err("请等待评论通路就绪");
        }
        let model = self.model.trim();
        if model.is_empty() || model.len() > 256 {
            return Err("请填写本机已有的模型名称");
        }
        let row = self
            .inbox
            .pending
            .get(i)
            .filter(|row| row.at >= now() - 600)
            .ok_or("评论已过期")?;
        let number = self.number + 1;
        let cmd = json!({"command":"ask","request_id":nonce()?,"host_revision":revision,
            "model":model,"question":row.text,
            "comment":{"target":self.target,"connection":connection,"number":number}});
        if !run.try_command(cmd) {
            return Err("控制请求繁忙，请稍后再试");
        }
        self.inbox.choose(i);
        self.number = number;
        self.pending = Some(Instant::now());
        self.note = format!("正在提交选答 #{number}");
        Ok(())
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        s: &Value,
        run: &Run,
        destinations: &[Destination],
        speaker: Option<&Live>,
    ) {
        let targets = destinations
            .iter()
            .enumerate()
            .filter_map(|(i, d)| d.platform.studio_comments().then_some(i + 1))
            .collect::<Vec<_>>();
        if targets.is_empty() {
            return;
        }
        if !targets.contains(&self.target) {
            if self.feed.is_some() {
                self.stop("原评论目标已停用");
            }
            self.target = targets[0];
        }
        let n = self.inbox.pending.len();
        let label = format!("观众评论 · {n} 条待选 · {}", self.status);
        egui::CollapsingHeader::new(label)
            .id_salt("studio-chat")
            .show(ui, |ui| {
                self.source(ui, s, &targets, destinations);
                if let Some(feed) = &mut self.feed
                    && (self.last.is_some() || self.waiting_for_chat)
                {
                    feed.check.show(ui, connection(s, self.target));
                }
                if !self.note.is_empty() {
                    ui.label(&self.note);
                }
                if self.feed.is_none() {
                    return;
                }
                let age = self
                    .last
                    .map(|t| format!("{} 秒前更新", t.elapsed().as_secs()))
                    .unwrap_or_else(|| "等待首批评论".into());
                ui.weak(format!(
                    "{age} · 收到 {} 条 · 过滤或移除 {} 条 · 读取中断 {} 次",
                    self.inbox.accepted, self.inbox.discarded, self.inbox.gaps
                ));
                if let Some(host) = speaker {
                    if let Some((name, age)) = host.last_warm() {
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
                        ui.weak("首次载入模型可能导致回答超时。可先在「本机模型问答」中预热。");
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.model)
                            .char_limit(256)
                            .hint_text("选答用的本地 Ollama 模型名称"),
                    );
                    ui.weak("只将选中的问题交给本机模型。评论回答必须先审核，未批准不会播出。");
                } else {
                    ui.weak("本场未启用虚拟主持，可查看和略过评论。");
                }
                ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("按昵称或正文筛选"));
                let filter = self.filter.trim().to_lowercase();
                let can = speaker.is_some_and(|v| v.selection_revision(s).is_some())
                    && !self.model.trim().is_empty()
                    && self.model.trim().len() <= 256
                    && self.pending.is_none()
                    && !self.inbox.withdraw
                    && connection(s, self.target).is_some();
                let mut action = None;
                egui::ScrollArea::vertical()
                    .max_height(260.)
                    .id_salt("studio-audience")
                    .show(ui, |ui| {
                        for (i, row) in self.inbox.pending.iter().enumerate() {
                            if !row.text.to_lowercase().contains(&filter)
                                && !row.author.to_lowercase().contains(&filter)
                            {
                                continue;
                            }
                            ui.push_id(row.serial, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.strong(&row.author);
                                    ui.weak(format!("{} 秒前", (now() - row.at).max(0)));
                                    if ui
                                        .add_enabled(can, egui::Button::new("生成待审回答"))
                                        .clicked()
                                    {
                                        action = Some((i, true));
                                    }
                                    if ui.button("略过").clicked() {
                                        action = Some((i, false));
                                    }
                                });
                                ui.label(&row.text);
                                ui.separator();
                            });
                        }
                    });
                if let Some((i, pick)) = action {
                    if pick {
                        if let Some(speaker) = speaker
                            && let Err(e) = self.pick(i, s, run, speaker)
                        {
                            self.note = e.into();
                        }
                    } else {
                        self.inbox.pending.remove(i);
                        self.inbox.discarded += 1;
                    }
                }
            });
    }
    fn source(
        &mut self,
        ui: &mut egui::Ui,
        s: &Value,
        targets: &[usize],
        destinations: &[Destination],
    ) {
        let name = |n: usize| format!("目标 {n} · {}", destinations[n - 1].platform.name());
        ui.horizontal_wrapped(|ui| {
            if self.feed.is_some() {
                let label = if destinations[self.target - 1].platform == Platform::Twitch {
                    &self.login
                } else {
                    &self.video
                };
                ui.label(format!("{} · {label}", name(self.target)));
                if ui.button("断开并清空评论").clicked() {
                    self.stop("已断开");
                }
                return;
            }
            egui::ComboBox::from_id_salt("studio-comments-target")
                .selected_text(name(self.target))
                .show_ui(ui, |ui| {
                    for &n in targets {
                        ui.selectable_value(&mut self.target, n, name(n));
                    }
                });
            let twitch = destinations[self.target - 1].platform == Platform::Twitch;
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
            let enabled = valid
                && connection(s, self.target).is_some()
                && !self.inbox.full
                && !self.inbox.withdraw;
            if ui.add_enabled(enabled, egui::Button::new(title)).clicked() {
                self.note.clear();
                let result = if twitch {
                    twitch::start(self.client.clone(), self.login.clone(), ui.ctx().clone())
                } else {
                    collector::connect(self.video.clone(), ui.ctx().clone())
                };
                match result {
                    Ok(feed) => {
                        self.feed = Some(feed);
                        self.status = "正在核对频道";
                    }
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
            if destinations[self.target - 1].platform == Platform::Twitch {
                ui.weak("填写 Twitch 公开客户端的 Client ID 和本人频道登录名。请勿输入密钥。只读本频道新评论，不补读断线消息。");
            }
            ui.weak("请先确认目标正在发送，人工核对频道与推流目标。一次连接一个评论源。");
        }
    }
}

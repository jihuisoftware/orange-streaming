//! Live-only operator inbox. Disconnect on session end, clear on revocation,
//! and never include message text in a draft, scene bundle or journal.
mod answer_watch;
mod answers;
pub(crate) mod cards;
mod collector;
#[cfg(test)]
pub(crate) mod draft_fixture;
pub(crate) mod guided;
mod inbox;
mod moderation;
mod panel;
mod rehearsal;
#[cfg(windows)]
pub(crate) use panel::Presenter;
mod sources;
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
use std::collections::BTreeMap;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

/// Destinations are frozen at launch or recovered from the running worker.
/// The presenter has only one voice, even with several active chat rooms.
#[derive(Default)]
pub(crate) struct Desk {
    // Reattach only when the saved approved catalogue matches the worker.
    catalogue_digest: String,
    library: orange_program::materials::Catalog,
    answer: Option<answers::Selection>,
    answer_watch: Option<answer_watch::Owner>,
    picking: Option<sources::Picker>,
    cards: cards::Panel,
    keywords: cards::keywords::Panel,
    polls: cards::poll::Panel,
    sources: BTreeMap<usize, Source>,
    focused: usize,
    page: usize,
    only_focused: bool,
    only_shortlist: bool,
    topics: crate::shortlist::topics::Browser<(RowId, u64)>,
    filter: String,
    mute_review: Option<moderation::Review>,
    number: u64,
    pending: Option<(usize, Instant)>,
    model: String,
    note: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct RowId {
    target: usize,
    serial: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnswerMode {
    Operator,
    Model,
}

enum AudienceAction {
    Sources,
    Manual,
    Answer,
    Skip,
    Mute,
    Card,
    ReplyCard,
}
struct Source {
    platform: Platform,
    start: i64,
    video: String,
    client: String,
    login: String,
    code: Option<(String, tokio::time::Instant)>,
    cleared: i64,
    target: usize,
    feed: Option<Feed>,
    practice: Option<rehearsal::Practice>,
    waiting_for_chat: bool,
    watch_stopped: bool,
    inbox: Inbox,
    withdrawals: u64,
    status: &'static str,
    last: Option<Instant>,
    // A fresh feed must never inherit an existing poll, even for the same room.
    poll_epoch: u64,
    reading: bool,
    note: String,
}
impl Default for Source {
    fn default() -> Self {
        Self {
            platform: Platform::default(),
            start: now(),
            video: String::new(),
            client: String::new(),
            login: String::new(),
            code: None,
            cleared: 0,
            target: 0,
            feed: None,
            practice: None,
            waiting_for_chat: false,
            watch_stopped: false,
            inbox: Inbox::default(),
            withdrawals: 0,
            status: "未连接",
            last: None,
            poll_epoch: 0,
            reading: false,
            note: String::new(),
        }
    }
}
fn destination(snapshot: &Value, number: usize) -> Option<&Value> {
    let id = if snapshot["room_comments"]["version"] == 1 {
        format!("output-{number}")
    } else {
        format!("target-{number}")
    };
    snapshot["destinations"]
        .as_array()?
        .iter()
        .find(|d| d["destination"] == id)
}
fn connection(snapshot: &Value, number: usize) -> Option<i64> {
    if number == 0 {
        return rehearsal::link(snapshot);
    }
    super::watch::connection(destination(snapshot, number)?)
}
impl Source {
    fn room(&self) -> String {
        if self.platform == Platform::Twitch {
            self.login.to_ascii_lowercase()
        } else {
            self.video.clone()
        }
    }

    fn connect(&mut self, feed: Feed) {
        self.watch_stopped = false;
        let room = self.room();
        if self.inbox.room != room {
            self.inbox.reset_local_filters();
            self.inbox.room = room;
            self.cleared = 0;
        }
        self.poll_epoch += 1;
        self.reading = false;
        self.feed = Some(feed);
        self.status = "正在核对频道";
        self.note.clear();
    }

    fn stop(&mut self, message: &'static str) {
        self.watch_stopped = self.feed.as_ref().is_some_and(|f| f.check.has_summary());
        self.reading = false;
        self.feed = None;
        self.practice = None;
        self.waiting_for_chat = false;
        self.code = None;
        self.status = message;
        self.inbox.clear();
        self.inbox.reset_local_filters();
        self.last = None;
        self.note.clear();
    }
    fn apply(&mut self, update: Update) {
        self.waiting_for_chat = matches!(&update, Update::Retry("awaiting_live_chat", _, _));
        match &update {
            Update::Page(_) | Update::Twitch(Notice::Ready) => self.reading = true,
            Update::Retry(..) | Update::Twitch(Notice::Gap(_)) => {
                self.reading = false;
                self.poll_epoch += 1;
                if !self.waiting_for_chat
                    && let Some(feed) = &mut self.feed
                {
                    feed.check.tick(None);
                }
            }
            _ => {}
        }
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
                    self.inbox.apply(
                        vec![event],
                        self.start.max(self.cleared.saturating_add(1)),
                        now(),
                    );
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
                if reset {
                    self.inbox.cursor_lost();
                }
                let delay = ms.div_ceil(1000);
                self.note = if reset {
                    format!("本路评论需重新核对。如有选答，请确认停声。至少 {delay} 秒后重试")
                } else {
                    format!("将在至少 {delay} 秒后重试")
                };
            }
            Update::Stop(reason) => self.stop(reason),
        }
    }
    fn status_link(&self, s: &Value) -> Option<i64> {
        if s["source"] != "publishing" || !(self.reading || self.waiting_for_chat) {
            return None;
        }
        connection(s, self.target)
    }

    fn tick(&mut self, s: &Value, stopping: bool) {
        if self.feed.is_some()
            && (stopping || destination(s, self.target).is_none_or(|d| d["enabled"] == false))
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
        // Process pending withdrawals and revocations before scheduling
        // another read. An invalidated link cannot start a new lookup.
        let link = self.status_link(s);
        if let Some(feed) = &mut self.feed {
            feed.check.tick(link);
        }
    }
}

impl Desk {
    pub(super) fn new(destinations: &[Destination], number: u64) -> Self {
        Self::from_platforms(
            destinations
                .iter()
                .enumerate()
                .map(|(i, d)| (i + 1, d.platform)),
            number,
        )
    }

    pub(crate) fn from_platforms(
        destinations: impl IntoIterator<Item = (usize, Platform)>,
        number: u64,
    ) -> Self {
        let start = now();
        let sources = destinations
            .into_iter()
            .filter(|(i, p)| (1..=16).contains(i) && p.studio_comments())
            .map(|(target, platform)| {
                (
                    target,
                    Source {
                        target,
                        platform,
                        start,
                        ..Default::default()
                    },
                )
            })
            .collect::<BTreeMap<_, _>>();
        Self {
            focused: sources.keys().next().copied().unwrap_or_default(),
            sources,
            number,
            ..Default::default()
        }
    }

    #[cfg(all(test, windows))]
    pub(crate) fn fixture_channel(
        &mut self,
        target: usize,
        model: &str,
    ) -> Box<dyn Fn(orange_youtube::Event)> {
        self.model = model.into();
        let (tx, rx) = tokio::sync::mpsc::channel(64);
        let source = self.sources.get_mut(&target).unwrap();
        let twitch = source.platform == Platform::Twitch;
        source.video = "fixture-channel".into();
        source.login = "fixture_local".into();
        source.connect(Feed::new(rx).0);
        if twitch {
            tx.try_send(Update::Twitch(Notice::Ready)).unwrap();
        }
        Box::new(move |event| {
            let update = if twitch {
                Update::Twitch(Notice::Event(event))
            } else {
                Update::Page(orange_youtube::Page {
                    channel: "fixture-channel".into(),
                    chat: "fixture-chat".into(),
                    next: None,
                    wait_ms: 1250,
                    ended: false,
                    events: vec![event],
                })
            };
            tx.try_send(update).unwrap();
        })
    }

    fn disconnect_all(&mut self) {
        self.mute_review = None;
        self.answer_watch = None;
        self.answer = None;
        self.picking = None;
        for source in self.sources.values_mut() {
            source.stop("已断开");
            source.watch_stopped = false;
        }
        self.only_shortlist = false;
        self.topics = Default::default();
        self.filter.clear();
        self.note.clear();
    }

    pub(super) fn release(&mut self, run: &Run) -> Result<(), &'static str> {
        self.release_with(|cmd| run.try_command(cmd))
    }
    pub(crate) fn release_with(
        &mut self,
        mut send: impl FnMut(Value) -> bool,
    ) -> Result<(), &'static str> {
        self.keywords.release(&mut send);
        self.disconnect_all();
        self.cards.release();
        self.polls = Default::default();
        self.withdraw(send)
    }

    // A late removal in A must never cancel the next selection in B.
    // Keep each actual selection number until the control queue accepts it.
    fn withdraw(&mut self, mut send: impl FnMut(Value) -> bool) -> Result<(), &'static str> {
        for source in self.sources.values_mut() {
            let Some(number) = source.inbox.withdraw else {
                continue;
            };
            if !send(json!({"command":"withdraw_comment","number":number})) {
                return Err("撤回请求等待发送，请勿批准回答");
            }
            source.inbox.withdraw = None;
            source.withdrawals += 1;
            if self.number == number {
                self.pending = None;
                self.note = format!(
                    "{} · 已请求取消选答 #{number}",
                    rehearsal::label(source.target)
                );
            }
        }
        Ok(())
    }

    pub(super) fn tick(&mut self, s: &Value, run: &Run) {
        self.poll(s, run.stopping(), |cmd| run.try_command(cmd));
    }

    pub(super) fn suspend_checks(&mut self) {
        for source in self.sources.values_mut() {
            if let Some(feed) = &mut source.feed {
                feed.check.tick(None);
            }
        }
    }

    #[cfg(windows)]
    pub(crate) fn card_materials(&self) -> &[orange_program::materials::Card] {
        &self.library.cards
    }
    pub(crate) fn editing_card(&self) -> bool {
        self.cards.editing() || self.polls.reviewing() || self.keywords.reviewing()
    }
    pub(super) fn graphics(
        &mut self,
        ui: &mut egui::Ui,
        s: &Value,
        run: &Run,
        materials: &[orange_program::materials::Card],
        editor: &mut crate::relay::scenes::Editor,
    ) {
        self.graphics_with(ui, s, Some(materials), editor, |cmd| run.try_command(cmd));
    }
    pub(crate) fn graphics_with(
        &mut self,
        ui: &mut egui::Ui,
        s: &Value,
        materials: Option<&[orange_program::materials::Card]>,
        editor: &mut crate::relay::scenes::Editor,
        mut send: impl FnMut(Value) -> bool,
    ) {
        let cards = materials.unwrap_or(&self.library.cards);
        self.cards.show(ui, &self.sources, s, &mut send, cards);
        self.keywords.show(
            ui,
            &mut self.sources,
            s,
            &editor.poll_collection().0.cards,
            !self.cards.busy() && !self.polls.busy(),
            &mut send,
        );
        self.polls.show(
            ui,
            &mut self.sources,
            s,
            &mut send,
            self.cards.can_draft(s),
            editor,
        );
    }
    pub(crate) fn poll(&mut self, s: &Value, stopping: bool, mut send: impl FnMut(Value) -> bool) {
        if let Some(latest) = s["comment_watch"]["last"]
            .as_u64()
            .or_else(|| s["room_comments"]["last"].as_u64())
        {
            self.number = self.number.max(latest);
        }
        for source in self.sources.values_mut() {
            source.tick(s, stopping);
        }
        self.sync_practice(s, stopping);
        if !self.sources.values().any(Source::connected) {
            self.filter.clear();
            self.page = 0;
            self.only_focused = false;
            self.only_shortlist = false;
            self.topics = Default::default();
        }
        self.refresh_mute(s, stopping);
        if let Some(watch) = &mut self.answer_watch
            && (stopping || !watch.tick(&self.sources, s, &mut send))
        {
            self.answer_watch = None;
        }
        self.polls.tick(&mut self.sources, s, stopping, &mut send);
        self.cards.tick(&mut self.sources, s, &mut send);
        self.keywords.tick(
            &mut self.sources,
            s,
            stopping,
            self.cards.busy() || self.polls.busy(),
            &mut send,
        );
        self.refresh_picker(s, stopping);
        if let Err(reason) = self.withdraw(send) {
            self.refresh_answer(s);
            self.note = reason.into();
            return;
        }
        if let Some((target, sent)) = self.pending {
            if s["cue"]["comment"]["number"] == self.number
                && s["cue"]["comment"]["target"] == target
            {
                self.pending = None;
                self.note = format!(
                    "{} · 选答 #{} 已受理，回答需人工审核",
                    rehearsal::label(target),
                    self.number
                );
            } else if sent.elapsed().as_secs() >= 5 {
                self.pending = None;
                self.note = "未确认本次选答，请核对主持状态与连接".into();
            }
        }
        self.refresh_answer(s);
    }

    // Withdrawal can be queued while the worker is still showing a draft.
    // Do not offer approval after the corresponding local selection is gone.
    pub(super) fn reviewable(&self, cue: &Value) -> bool {
        let tag = &cue["comment"];
        if tag.is_null() {
            return true;
        }
        let (Some(number), Some(target)) = (tag["number"].as_u64(), tag["target"].as_u64()) else {
            return false;
        };
        number == self.number
            && self
                .sources
                .get(&(target as usize))
                .is_some_and(|source| source.connected() && source.inbox.selected(number))
    }

    fn busy(&self) -> bool {
        self.pending.is_some() || self.sources.values().any(|v| v.inbox.withdraw.is_some())
    }

    #[cfg(test)]
    fn pick(
        &mut self,
        id: RowId,
        s: &Value,
        run: &Run,
        speaker: &Live,
    ) -> Result<(), &'static str> {
        let revision = speaker
            .selection_revision(s)
            .ok_or("请等待主持角色和问答通路就绪")?;
        self.submit(id, s, revision, |cmd| run.try_command(cmd))
    }

    fn submit(
        &mut self,
        id: RowId,
        s: &Value,
        revision: u64,
        send: impl FnOnce(Value) -> bool,
    ) -> Result<(), &'static str> {
        self.select_answer(id, s, revision, AnswerMode::Model, send)
    }

    fn select_answer(
        &mut self,
        id: RowId,
        s: &Value,
        revision: u64,
        mode: AnswerMode,
        send: impl FnOnce(Value) -> bool,
    ) -> Result<(), &'static str> {
        self.submit_answer(id, s, revision, mode, None, send)
    }

    fn submit_answer(
        &mut self,
        id: RowId,
        s: &Value,
        revision: u64,
        mode: AnswerMode,
        picks: Option<orange_program::materials::Picks>,
        send: impl FnOnce(Value) -> bool,
    ) -> Result<(), &'static str> {
        if let Some(p) = &picks
            && (s["answer_sources_version"] != 1 || self.library.resolve(p).is_none())
        {
            return Err("指定资料有变化，请重新选择");
        }
        if self.busy() {
            return Err("请等待评论通路就绪");
        }
        let target = id.target;
        let connection = connection(s, target).ok_or("推流连接未就绪")?;
        let source = self
            .sources
            .get_mut(&target)
            .filter(|v| v.connected())
            .ok_or("评论已断开")?;
        let model = self.model.trim();
        if mode == AnswerMode::Operator && s["manual_answer_version"] != 1 {
            return Err("本场媒体进程不支持人工拟答");
        }
        if mode == AnswerMode::Model && (model.is_empty() || model.len() > 256) {
            return Err("请填写本机已有的模型名称");
        }
        let (i, row) = source
            .inbox
            .pending
            .iter()
            .enumerate()
            .find(|(_, row)| row.serial == id.serial && row.at >= now() - 600)
            .ok_or("评论已过期或撤回")?;
        let number = self.number.checked_add(1).ok_or("本场选答编号已用完")?;
        let mut cmd = json!({"request_id":nonce()?,"host_revision":revision,
            "comment":{"target":target,"connection":connection,"number":number}});
        if s["room_comments"]["version"] == 1 {
            cmd["comment"]["room_output"] = true.into();
        }
        if mode == AnswerMode::Operator {
            cmd["command"] = "prepare_answer".into();
        } else {
            cmd["command"] = "ask".into();
            cmd["model"] = model.into();
            cmd["question"] = row.text.as_str().into();
        }
        if let Some(p) = &picks {
            cmd["sources"] = json!(p);
        }
        let watch = answer_watch::Owner::prepare(&mut cmd, s, id, number, connection)?;
        if !send(cmd) {
            return Err("控制请求繁忙，请稍后再试");
        }
        self.answer_watch = watch;
        self.picking = None;
        self.answer = Some(answers::Selection::new(
            number,
            id,
            connection,
            &row.text,
            &self.library,
            mode,
            picks,
        ));
        source.inbox.choose(i, number);
        self.number = number;
        self.pending = Some((target, Instant::now()));
        self.note = format!("{} · 正在提交选答 #{number}", rehearsal::label(target));
        Ok(())
    }

    fn skip(&mut self, id: RowId) {
        if let Some(source) = self.sources.get_mut(&id.target)
            && let Some(i) = source
                .inbox
                .pending
                .iter()
                .position(|r| r.serial == id.serial)
        {
            source.inbox.pending.remove(i);
            source.inbox.discarded += 1;
        }
    }
}

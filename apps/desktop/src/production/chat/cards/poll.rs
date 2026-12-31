//! One operator-approved poll at a time. The prompt follows the actual
//! on-air card. Votes are private to the inbox of each subscribed chat.
#[cfg(test)]
use super::Run;
use super::{Preview, Result, Sources, Stamp, connection, egui, json, nonce};
use orange_program::scene::card::{
    Origin,
    poll::{Board, MAX_VOTERS, Next},
};
use serde_json::Value;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

mod collection;
pub(crate) use collection::Library;
mod followup;
mod panel;
mod scenes;
#[cfg(test)]
mod tests;

const WAIT: Duration = Duration::from_secs(4);
const DRAIN: Duration = Duration::from_secs(5);
const SOURCE_CHANGED: &str = "评论读取或推流连接发生变化，投票已取消。";
const CHANGED: &str = "投票或节目状态已变化，请重新预览。";

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

struct Form {
    question: String,
    choices: Vec<String>,
    seconds: u16,
    excluded: BTreeSet<usize>,
    cards: followup::Links,
    routes: scenes::Routes,
}
impl Default for Form {
    fn default() -> Self {
        Self {
            question: String::new(),
            choices: vec![String::new(); 2],
            seconds: 30,
            excluded: BTreeSet::new(),
            cards: Default::default(),
            routes: Default::default(),
        }
    }
}
impl Form {
    fn example() -> Self {
        Self {
            question: "下一站去看谁？".into(),
            choices: ["橘猫", "小狗", "小兔", "鹦鹉"].map(String::from).into(),
            ..Self::default()
        }
    }

    fn prepare(&self, sources: &Sources, s: &Value) -> Result<Board> {
        let mut selected = Vec::new();
        for (&id, src) in sources {
            if src.feed.is_none() || self.excluded.contains(&id) {
                continue;
            }
            if !src.reading {
                return Err("请等待勾选的评论来源开始读取，或取消勾选该路。");
            }
            selected.push(Origin {
                target: id.try_into().map_err(|_| CHANGED)?,
                connection: connection(s, id).ok_or("请等待选中的推流目标恢复发送。")?,
            });
        }
        if selected.is_empty() && !local(s) {
            return Err("请先在「观众评论」连接并选择至少一个正在读取的聊天室。");
        }
        Ok(Board {
            question: self.question.trim().into(),
            choices: self.choices.iter().map(|c| c.trim().to_owned()).collect(),
            sources: selected,
            seconds: self.seconds,
            counts: None,
            continuation: None,
        })
    }
}

fn local(s: &Value) -> bool {
    s["destinations"].as_array().is_some_and(Vec::is_empty)
}

fn epochs(board: &Board, sources: &Sources, s: &Value) -> Result<Vec<u64>> {
    if local(s) != board.sources.is_empty() {
        return Err(SOURCE_CHANGED);
    }
    board
        .sources
        .iter()
        .map(|origin| {
            let id = usize::from(origin.target);
            let source = sources.get(&id).ok_or(SOURCE_CHANGED)?;
            if source.feed.is_none()
                || !source.reading
                || connection(s, id) != Some(origin.connection)
            {
                return Err(SOURCE_CHANGED);
            }
            Ok(source.poll_epoch)
        })
        .collect()
}

struct Review {
    cards: followup::Links,
    preview: Preview,
    board: Board,
    epochs: Vec<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Starting(Instant),
    Open,
    Closing(Instant),
    Draining(Instant),
    Closed,
    Posting(Instant),
}

struct Round {
    board: Board,
    cards: followup::Links,
    stamp: Stamp,
    epochs: Vec<u64>,
    id: String,
    phase: Phase,
    last_ping: Option<Instant>,
    totals: Vec<u32>,
    per_target: Vec<Vec<u32>>,
}

impl Round {
    fn begin(review: Review, id: String) -> Self {
        Self {
            totals: vec![0; review.board.choices.len()],
            per_target: Vec::new(),
            cards: review.cards,
            board: review.board,
            stamp: review.preview.stamp,
            epochs: review.epochs,
            phase: Phase::Starting(Instant::now()),
            last_ping: None,
            id,
        }
    }
    fn result(&self) -> Result<Board> {
        if self.phase != Phase::Closed {
            return Err("请等待投票结束。");
        }
        Ok(Board {
            counts: Some(self.totals.clone()),
            seconds: 10,
            ..self.board.clone()
        })
    }
    fn verify(&self, sources: &Sources, s: &Value) -> Result<()> {
        if s["session_id"] != self.stamp.session
            || s["standby"]["active"] != false
            || s["standby"]["pending"] != false
            || s["standby"]["revision"] != self.stamp.gate
        {
            return Err("本场结束或进入备用，投票已取消。");
        }
        if epochs(&self.board, sources, s)? != self.epochs {
            return Err(SOURCE_CHANGED);
        }
        Ok(())
    }
    fn for_each(&self, sources: &mut Sources, mut apply: impl FnMut(&mut super::super::Inbox)) {
        for origin in &self.board.sources {
            if let Some(src) = sources.get_mut(&usize::from(origin.target)) {
                apply(&mut src.inbox);
            }
        }
    }
    fn total(&mut self, sources: &Sources) -> Result<()> {
        if self.board.sources.is_empty() {
            return Ok(());
        }
        self.totals.fill(0);
        self.per_target.clear();
        for origin in &self.board.sources {
            let counts = sources
                .get(&usize::from(origin.target))
                .ok_or(SOURCE_CHANGED)?
                .inbox
                .totals()?;
            for (sum, n) in self.totals.iter_mut().zip(counts) {
                *sum += n;
            }
            self.per_target.push(counts.to_vec());
        }
        Ok(())
    }
    fn simulate(&mut self, i: usize) {
        if self.phase == Phase::Open
            && self.board.sources.is_empty()
            && self.totals.iter().sum::<u32>() < MAX_VOTERS
            && let Some(n) = self.totals.get_mut(i)
        {
            *n += 1;
        }
    }
    fn finish_early(
        &mut self,
        sources: &mut Sources,
        send: impl FnOnce(Value) -> bool,
    ) -> Result<()> {
        if self.phase != Phase::Open {
            return Err(CHANGED);
        }
        if !send(json!({"command":"hide_card","id":self.id})) {
            return Err("控制通路忙，请稍后再试");
        }
        let deadline = now_ms();
        self.for_each(sources, |inbox| inbox.close_poll(deadline));
        self.phase = Phase::Closing(Instant::now());
        Ok(())
    }

    fn tick(
        &mut self,
        sources: &mut Sources,
        s: &Value,
        send: &mut impl FnMut(Value) -> bool,
        note: &mut String,
    ) -> Result<()> {
        self.verify(sources, s)?;
        let card = &s["card"];
        let visible = card["id"] == self.id && card["start_sample_48k"].is_u64();
        let revision = card["revision"].as_u64().ok_or(CHANGED)?;
        match self.phase {
            Phase::Starting(since) => {
                if !visible {
                    if since.elapsed() >= WAIT || revision > self.stamp.version + 1 {
                        return Err("未确认投票上屏，已取消。");
                    }
                    return Ok(());
                }
                let remaining = card["remaining_ms"].as_i64().ok_or(CHANGED)?;
                if remaining <= 0
                    || remaining > i64::from(self.board.seconds) * 1000
                    || revision != self.stamp.version + 1
                {
                    return Err(CHANGED);
                }
                // Start intake only once the actual worker has painted the question.
                // Absolute bounds also prevent a late provider page from importing
                // earlier votes after the registration window has closed.
                let at = now_ms();
                self.for_each(sources, |inbox| {
                    inbox.start_poll(at, at + remaining, self.board.choices.len())
                });
                self.phase = Phase::Open;
            }
            Phase::Closed => return Ok(()),
            Phase::Posting(since) => {
                if visible {
                    self.phase = Phase::Closed;
                } else if since.elapsed() >= WAIT {
                    self.phase = Phase::Closed;
                    // A failed result submission cannot change the closed vote.
                    // Retrying still requires a new preview and confirmation.
                    *note = "未确认结果上屏。票数已保留，请核对节目监看后再试。".into();
                }
                return Ok(());
            }
            Phase::Closing(since) if since.elapsed() >= WAIT && visible => {
                return Err("无法确认投票结束，已取消。");
            }
            _ => {}
        }
        if matches!(self.phase, Phase::Open | Phase::Closing(_)) {
            if visible {
                if self
                    .last_ping
                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(650))
                    && let Some(at) = card["now_ms"].as_u64()
                    && send(json!({"command":"renew_card","id":self.id,"issued_ms":at}))
                {
                    self.last_ping = Some(Instant::now());
                }
            } else {
                // A manual replacement, a stale status page and an operator
                // cancellation must never be mistaken for a completed vote.
                if revision != self.stamp.version + 2
                    || !(card["last"] == "expired"
                        || (matches!(self.phase, Phase::Closing(_)) && card["last"] == "hidden"))
                {
                    return Err("投票被撤下、替换或中断，未发布结果。");
                }
                let deadline = now_ms();
                self.for_each(sources, |inbox| inbox.close_poll(deadline));
                self.phase = Phase::Draining(Instant::now());
            }
        }
        self.total(sources)?;
        if let Phase::Draining(since) = self.phase
            && (self.board.sources.is_empty() || since.elapsed() >= DRAIN)
        {
            self.for_each(sources, |inbox| inbox.end_poll());
            self.phase = Phase::Closed;
        }
        Ok(())
    }
}

#[derive(Default)]
pub(in crate::production::chat) struct Panel {
    form: Form,
    browsing: bool,
    round: Option<Round>,
    // Retain only the frozen previous totals until the new prompt is visible.
    previous: Option<Round>,
    review: Option<Review>,
    followup: Option<followup::Review>,
    pending_card: Option<(String, Instant)>,
    hiding: Option<String>,
    note: String,
}

impl Panel {
    pub(in crate::production::chat) fn busy(&self) -> bool {
        self.reviewing()
            || self.round.is_some()
            || self.pending_card.is_some()
            || self.hiding.is_some()
    }
    pub(in crate::production::chat) fn reviewing(&self) -> bool {
        self.review.is_some() || self.followup.is_some() || self.browsing
    }
    fn board(&self, sources: &Sources, s: &Value, next: Option<Next>) -> Result<Board> {
        if let Some(round) = &self.round {
            round.verify(sources, s)?;
            if let Some(kind) = next {
                if s["card"]["poll_continuations"] != true || round.phase != Phase::Closed {
                    return Err(CHANGED);
                }
                return round.board.next(&round.totals, kind);
            }
            round.result()
        } else if next.is_none() {
            self.form.prepare(sources, s)
        } else {
            Err(CHANGED)
        }
    }
    fn preview(&mut self, ctx: &egui::Context, sources: &Sources, s: &Value) -> Result<()> {
        self.prepare_review(ctx, sources, s, None)
    }
    fn prepare_review(
        &mut self,
        ctx: &egui::Context,
        sources: &Sources,
        s: &Value,
        next: Option<Next>,
    ) -> Result<()> {
        if s["card"]["poll_version"] != 1 {
            return Err("当前媒体进程不支持投票。");
        }
        let board = self.board(sources, s, next)?;
        self.review = Some(Review {
            cards: self.round.as_ref().map_or(self.form.cards, |r| r.cards),
            preview: Preview::prepare(ctx, Stamp::read(s).ok_or(CHANGED)?, &board.graphic()?)?,
            epochs: epochs(&board, sources, s)?,
            board,
        });
        self.note.clear();
        Ok(())
    }
    fn submit(
        &mut self,
        sources: &Sources,
        s: &Value,
        send: impl FnOnce(Value) -> bool,
    ) -> Result<()> {
        let review = self.review.take().ok_or("请先预览投票。")?;
        let next = review
            .board
            .continuation
            .as_ref()
            .filter(|_| review.board.counts.is_none())
            .map(|c| c.kind);
        let stamp = &review.preview.stamp;
        if Stamp::read(s).as_ref() != Some(stamp)
            || s["card"]["poll_version"] != 1
            || self.board(sources, s, next)? != review.board
            || epochs(&review.board, sources, s)? != review.epochs
        {
            return Err(CHANGED);
        }
        let id = nonce()?;
        let issued_ms = s["card"]["now_ms"].as_u64().ok_or(CHANGED)?;
        if !send(
            json!({"command":"show_card","edit":{"id":id,"scene":stamp.scene,"gate":stamp.gate,
            "expected":stamp.version,"issued_ms":issued_ms,"origin":null,"spec":review.board}}),
        ) {
            return Err("控制通路忙，请重新核对投票。");
        }
        if next.is_some() {
            self.previous = self.round.replace(Round::begin(review, id));
        } else if let Some(round) = &mut self.round {
            round.id = id;
            round.phase = Phase::Posting(Instant::now());
        } else {
            self.round = Some(Round::begin(review, id));
        }
        self.note.clear();
        Ok(())
    }
    fn cancel(&mut self, sources: &mut Sources, reason: &str) {
        self.browsing = false;
        self.review = None;
        self.followup = None;
        self.pending_card = None;
        self.previous = None;
        if let Some(round) = self.round.take() {
            round.for_each(sources, |inbox| inbox.end_poll());
            self.hiding = Some(round.id);
        }
        self.note = reason.into();
    }
    pub(in crate::production::chat) fn tick(
        &mut self,
        sources: &mut Sources,
        s: &Value,
        stopping: bool,
        mut send: impl FnMut(Value) -> bool,
    ) {
        if stopping {
            self.cancel(sources, "");
        } else if let Some(round) = &mut self.round
            && let Err(e) = round.tick(sources, s, &mut send, &mut self.note)
        {
            // A refused or timed-out successor cannot erase a closed tally.
            // Source replacement, standby and session loss still invalidate it.
            let restore = self
                .previous
                .take()
                .filter(|old| old.verify(sources, s).is_ok());
            self.cancel(sources, e);
            if let Some(old) = restore {
                self.round = Some(old);
                self.note = "未确认新一轮上屏。上一轮票数已保留，请重新核对。".into();
            }
        } else if self.previous.is_some()
            && self.round.as_ref().is_some_and(|r| r.phase == Phase::Open)
        {
            self.previous = None;
            self.form.routes.reset_feedback();
        }
        if let Some(review) = &self.review
            && (Stamp::read(s).as_ref() != Some(&review.preview.stamp)
                || epochs(&review.board, sources, s).as_ref() != Ok(&review.epochs))
        {
            self.review = None;
            self.note = CHANGED.into();
        }
        self.check_followup(s);
        if let Some(id) = &self.hiding
            && send(json!({"command":"hide_card","id":id}))
        {
            self.hiding = None;
        }
    }
}

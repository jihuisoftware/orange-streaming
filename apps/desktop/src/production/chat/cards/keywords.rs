//! Session-only automatic replies. The viewer supplies an exact selector,
//! never any of the text sent to the media worker.
use super::*;
use crate::production::playlist::CardLibrary;
use orange_program::gesture::{Action, Edit, Status};
use std::collections::BTreeSet;

mod panel;
mod phrases;
#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests;

const CHANGED: &str = "场景、场次或评论连接已变化，关键词回应已停止。";
const BUSY: &str = "请先结束投票、场景轮播或信息卡，再核对关键词。";
const TIMEOUT: &str = "已到本次授权上限，关键词回应已停止。";

// Freeze the actor and the handoff generation during review. Action
// revisions change on every cue, so bind those only when a match arrives.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Presenter {
    renderer: u64,
    host: Option<u64>,
    greet_ms: u32,
    blink: bool,
}
impl Presenter {
    fn read(s: &Value) -> Option<Self> {
        if s["card"]["keyword_gesture_version"] != 1 || s["scene"]["host_present"] != true {
            return None;
        }
        let handoff = &s["handoff"];
        let host = if handoff.is_null() {
            None
        } else if handoff["human"] == false && handoff["pending"] == false {
            Some(handoff["revision"].as_u64()?)
        } else {
            return None;
        };
        let status: Status = serde_json::from_value(s["gesture"].clone()).ok()?;
        Some(Self {
            renderer: s["scene"]["renderer_pid"]
                .as_u64()
                .filter(|pid| *pid != 0)?,
            host,
            greet_ms: status.greet_ms,
            blink: status.blink,
        })
    }
    fn supports(self, action: Action) -> bool {
        match action {
            Action::Greet => (1..=120000).contains(&self.greet_ms),
            Action::Blink => self.blink,
            Action::Stop => false,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Rule {
    action: Option<Action>,
    word: String,
    aliases: Vec<String>,
    spec: Spec,
    direction: Option<Direction>,
}
impl Rule {
    fn from_card(card: &Spec, practice: bool) -> Result<Self> {
        let word = card.title.trim();
        if word.is_empty() || !word.chars().any(char::is_alphabetic) {
            return Err("请使用含汉字或字母的卡片标题作为关键词。");
        }
        card.validate(None)?;
        if !(3..=30).contains(&card.seconds) {
            return Err("关键词回应的卡片时长应为 3 至 30 秒。");
        }
        let mut spec = card.clone();
        let direction = spec.scroll.take();
        let origin = Origin {
            target: if practice { 0 } else { 1 },
            connection: 1,
        };
        spec.title = origin.reply_title().into();
        spec.validate_reply(Some(origin))?;
        Ok(Self {
            action: None,
            word: word.to_owned(),
            aliases: Vec::new(),
            spec,
            direction,
        })
    }
    fn words(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.word.as_str()).chain(self.aliases.iter().map(String::as_str))
    }
    fn matches(&self, text: &str) -> bool {
        let text = text.trim();
        self.words().any(|word| word.eq_ignore_ascii_case(text))
    }
    fn command(&self, s: &Value, stamp: &Stamp, pin: Pin, id: &str) -> Result<Value> {
        let origin = Some(pin.origin());
        self.spec.validate_reply(origin)?;
        let spec = if let Some(direction) = self.direction {
            let ticker = Ticker {
                spec: self.spec.clone(),
                direction,
                reply: true,
            };
            ticker.validate(origin)?;
            json!({"ticker":ticker})
        } else {
            json!({"reply":self.spec})
        };
        let issued = s["card"]["now_ms"].as_u64().ok_or(CHANGED)?;
        let mut command = json!({"command":"show_card","edit":{"id":id,"scene":stamp.scene,"gate":stamp.gate,
            "expected":stamp.version,"issued_ms":issued,"origin":origin,"keyword_reply":true,"spec":spec}});
        if let Some(action) = self.action {
            let status: Status =
                serde_json::from_value(s["gesture"].clone()).map_err(|_| CHANGED)?;
            let edit = Edit {
                revision: status.revision,
                action,
            };
            if status.allows_reaction(edit) {
                command["edit"]["keyword_gesture"] = json!(edit);
            }
        }
        Ok(command)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Feed {
    target: usize,
    link: i64,
    epoch: u64,
}
impl Feed {
    fn read(sources: &Sources, s: &Value, target: usize) -> Option<Self> {
        let src = sources.get(&target)?;
        let local = s["destinations"].as_array()?.is_empty();
        if (target == 0) != local || !src.connected() || !src.reading || src.inbox.full {
            return None;
        }
        Some(Self {
            target,
            link: connection(s, target)?,
            epoch: src.poll_epoch,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Limits {
    seconds: u16,
    attempts: u16,
    minutes: u16,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            seconds: 15,
            attempts: 10,
            minutes: 10,
        }
    }
}
#[derive(Default)]
struct Selection {
    cards: BTreeSet<[u8; 32]>,
    aliases: BTreeMap<[u8; 32], String>,
    reactions: BTreeMap<[u8; 32], Action>,
    targets: BTreeSet<usize>,
    limits: Limits,
}
#[derive(PartialEq, Eq)]
struct Plan {
    presenter: Option<Presenter>,
    stamp: Stamp,
    feeds: Vec<Feed>,
    rules: Vec<Rule>,
    limits: Limits,
}
fn ready(s: &Value) -> Result<Stamp> {
    if s["card"]["keyword_version"] != 1
        || s["card"]["reply_version"] != 1
        || s["scene"]["playlist"]["active"] == true
        || s["scene"]["playlist"]["card"].is_object()
    {
        return Err(CHANGED);
    }
    Stamp::read(s).ok_or(CHANGED)
}
impl Selection {
    fn plan(&self, sources: &Sources, s: &Value, cards: &CardLibrary) -> Result<Plan> {
        let stamp = ready(s)?;
        if !s["card"]["id"].is_null() {
            return Err(BUSY);
        }
        if self.targets.is_empty() || self.cards.is_empty() {
            return Err("请选择评论来源和至少一张回应卡。");
        }
        if !(5..=300).contains(&self.limits.seconds)
            || !(1..=100).contains(&self.limits.attempts)
            || !(1..=60).contains(&self.limits.minutes)
        {
            return Err("请检查授权时长和次数。");
        }
        let feeds = self
            .targets
            .iter()
            .map(|&i| Feed::read(sources, s, i).ok_or(CHANGED))
            .collect::<Result<Vec<_>>>()?;
        let mut rules = Vec::new();
        let mut presenter = None;
        let sheet = phrases::Sheet::from_selection(self);
        for (key, mut rule) in sheet.resolve(cards, feeds[0].target == 0)? {
            if let Some(&action) = self.reactions.get(&key) {
                presenter = Some(
                    Presenter::read(s)
                        .filter(|p| p.supports(action))
                        .ok_or("请检查当前形象是否支持所选动作，或改为仅显示卡片。")?,
                );
                rule.action = Some(action);
            }
            if rule.direction.is_some() && s["card"]["ticker_version"] != 1 {
                return Err("本场不支持滚动回应。");
            }
            rules.push(rule);
        }
        Ok(Plan {
            presenter,
            stamp,
            feeds,
            rules,
            limits: self.limits,
        })
    }
}

struct Review {
    plan: Plan,
    image: Preview,
    index: usize,
    visited: Vec<bool>,
}
impl Review {
    fn image(ctx: &egui::Context, plan: &Plan, index: usize) -> Result<Preview> {
        let rule = plan.rules.get(index).ok_or(CHANGED)?;
        Preview::build(ctx, plan.stamp.clone(), &rule.spec, rule.direction)
    }
    fn new(ctx: &egui::Context, plan: Plan) -> Result<Self> {
        let image = Self::image(ctx, &plan, 0)?;
        let mut visited = vec![false; plan.rules.len()];
        visited[0] = true;
        Ok(Self {
            plan,
            image,
            index: 0,
            visited,
        })
    }
    fn page(&mut self, ctx: &egui::Context, index: usize) -> Result<()> {
        self.image = Self::image(ctx, &self.plan, index)?;
        self.visited[index] = true;
        self.index = index;
        Ok(())
    }
    fn confirm(self, current: Plan, sources: &Sources) -> Result<Armed> {
        if self.plan != current || !self.visited.iter().all(|v| *v) {
            return Err("请重新核对每张回应卡和评论来源。");
        }
        let cursors = current
            .feeds
            .iter()
            .map(|f| sources[&f.target].inbox.accepted)
            .collect();
        Ok(Armed {
            plan: current,
            cursors,
            eligible_since_ms: chrono::Utc::now().timestamp_millis(),
            started: Instant::now(),
            last: None,
            used: BTreeSet::new(),
            lease: None,
        })
    }
}

struct Armed {
    plan: Plan,
    cursors: Vec<u64>,
    eligible_since_ms: i64,
    started: Instant,
    last: Option<Instant>,
    used: BTreeSet<(usize, [u8; 32])>,
    lease: Option<Lease>,
}
impl Armed {
    fn remaining(&self) -> u64 {
        u64::from(self.plan.limits.minutes)
            .saturating_mul(60)
            .saturating_sub(self.started.elapsed().as_secs())
    }
    fn cooldown(&self) -> u64 {
        self.last.map_or(0, |t| {
            u64::from(self.plan.limits.seconds).saturating_sub(t.elapsed().as_secs())
        })
    }
    fn stop(&mut self, send: &mut impl FnMut(Value) -> bool) {
        if let Some(old) = self.lease.take() {
            send(json!({"command":"hide_card","id":old.id}));
        }
    }
    fn tick(
        &mut self,
        sources: &mut Sources,
        s: &Value,
        busy: bool,
        send: &mut impl FnMut(Value) -> bool,
    ) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        let stamp = ready(s)?;
        let original = &self.plan.stamp;
        if stamp.scene != original.scene
            || stamp.gate != original.gate
            || stamp.resolution != original.resolution
            || stamp.session != original.session
            || self
                .plan
                .presenter
                .is_some_and(|p| Presenter::read(s) != Some(p))
            || self
                .plan
                .feeds
                .iter()
                .any(|feed| Feed::read(sources, s, feed.target) != Some(*feed))
            || (s["card"]["ticker_version"] != 1
                && self.plan.rules.iter().any(|r| r.direction.is_some()))
        {
            return Err(CHANGED);
        }
        if self.remaining() == 0 {
            return Err(TIMEOUT);
        }
        if let Some(lease) = &self.lease
            && !lease.seen
            && lease.submitted.elapsed() >= Duration::from_secs(4)
            && s["card"]["id"] != lease.id
        {
            return Err("未确认回复上屏，关键词回应已停止，请核对节目。");
        }
        if let Some(lease) = &mut self.lease
            && !lease.maintain(sources, s, send)
        {
            self.lease = None;
        }
        let full = self.used.len() >= usize::from(self.plan.limits.attempts);
        if full && self.lease.is_none() {
            return Err(TIMEOUT);
        }
        let blocked = busy
            || full
            || self.lease.is_some()
            || !s["card"]["id"].is_null()
            || self.cooldown() > 0;
        if blocked {
            self.eligible_since_ms = self.eligible_since_ms.max(now);
        }
        let mut candidate = None;
        for (feed, cursor) in self.plan.feeds.iter().zip(&mut self.cursors) {
            let inbox = &sources[&feed.target].inbox;
            // Consume the whole page even if busy. A skipped or held message
            // cannot trigger later when the overlay becomes available.
            let floor = std::mem::replace(cursor, inbox.accepted);
            if blocked || floor >= inbox.accepted {
                continue;
            }
            for row in &inbox.pending {
                let account = (feed.target, row.account());
                if row.serial < floor
                    || row.screen_reply
                    || self.used.contains(&account)
                    || row.posted_ms < self.eligible_since_ms
                    || !(0..=15_000).contains(&now.saturating_sub(row.posted_ms))
                    || row.received < self.started
                    || row.received.elapsed() > Duration::from_secs(15)
                {
                    continue;
                }
                if let Some(rule) = self.plan.rules.iter().find(|r| r.matches(&row.text)) {
                    let pin = Pin {
                        row: RowId {
                            target: feed.target,
                            serial: row.serial,
                        },
                        link: feed.link,
                    };
                    if candidate
                        .as_ref()
                        .is_none_or(|(at, _, _, _)| row.received < *at)
                    {
                        candidate = Some((row.received, account, pin, rule));
                    }
                }
            }
        }
        if let Some((_, account, pin, rule)) = candidate {
            if !pin.present(sources, s) {
                return Err(CHANGED);
            }
            let id = nonce()?;
            if !send(rule.command(s, &stamp, pin, &id)?) {
                return Err("控制请求繁忙，关键词回应已停止。");
            }
            let submitted = Instant::now();
            self.used.insert(account);
            self.last = Some(submitted);
            self.eligible_since_ms = now + 1000 * i64::from(self.plan.limits.seconds);
            self.lease = Some(Lease {
                pin,
                id,
                submitted,
                seen: false,
                last_ping: None,
            });
        }
        Ok(())
    }
}

#[derive(Default)]
pub(in crate::production::chat) struct Panel {
    selected: Selection,
    phrases: phrases::Transfer,
    trial: String,
    review: Option<Review>,
    active: Option<Armed>,
    note: String,
}

impl Panel {
    pub(in crate::production::chat) fn reviewing(&self) -> bool {
        self.review.is_some()
    }
    pub(in crate::production::chat) fn release(&mut self, send: &mut impl FnMut(Value) -> bool) {
        if let Some(a) = &mut self.active {
            a.stop(send);
        }
        *self = Self::default();
    }
    pub(in crate::production::chat) fn tick(
        &mut self,
        sources: &mut Sources,
        s: &Value,
        stopping: bool,
        busy: bool,
        send: &mut impl FnMut(Value) -> bool,
    ) {
        if stopping {
            self.release(send);
            return;
        }
        if let Some(a) = &mut self.active
            && let Err(msg) = a.tick(sources, s, busy, send)
        {
            self.release(send);
            self.note = msg.into();
        }
    }
}

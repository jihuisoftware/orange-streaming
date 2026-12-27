//! Compact, content-free records for one team playout generation.
//! Dispatch acknowledgement and local media completion are independent.
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

pub const WINDOW: usize = 16;
pub const PAGE: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Thinking,
    AwaitingReview,
    Approved,
    Synthesizing,
    Speaking,
    Finished,
    Rejected,
    Cancelled,
    Failed,
    Expired,
}
impl Stage {
    pub fn terminal(self) -> bool {
        self >= Self::Finished
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Thinking => "生成中",
            Self::AwaitingReview => "待审核",
            Self::Approved => "已批准",
            Self::Synthesizing => "合成中",
            Self::Speaking => "播报中",
            Self::Finished => "节目端完成",
            Self::Rejected => "已退回",
            Self::Cancelled => "已取消",
            Self::Failed => "播报失败",
            Self::Expired => "已超时",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub receipt: i64,
    pub turn: u64,
    pub stage: Stage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_48k: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onset_48k: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub samples: Option<u64>,
}
impl Report {
    pub fn valid(self) -> bool {
        const MAX: u64 = i64::MAX as u64;
        if self.receipt <= 0 || self.turn == 0 || self.turn > MAX {
            return false;
        }
        if self.stage == Stage::Finished {
            let (Some(start), Some(n)) = (self.start_48k, self.samples) else {
                return false;
            };
            if n == 0
                || start
                    .checked_add(n)
                    .is_none_or(|end| end > MAX || self.onset_48k.is_some_and(|t| t >= end))
            {
                return false;
            }
        } else if self.samples.is_some() {
            return false;
        }
        if let Some(start) = self.start_48k {
            if start > MAX || self.stage < Stage::Speaking || self.stage == Stage::Rejected {
                return false;
            }
            // Energy is measured in 20 ms windows. The first voiced window
            // may start just before the first submitted source sample.
            self.onset_48k
                .is_none_or(|t| t <= MAX && t >= start.saturating_sub(960))
        } else {
            self.onset_48k.is_none() && self.stage != Stage::Speaking
        }
    }
    pub fn follows(self, prior: Self) -> bool {
        self.valid()
            && self.receipt == prior.receipt
            && self.turn == prior.turn
            && !prior.stage.terminal()
            && self.stage >= prior.stage
            && self != prior
            && (!matches!(self.stage, Stage::Rejected) || prior.stage <= Stage::AwaitingReview)
            && prior.start_48k.is_none_or(|t| self.start_48k == Some(t))
            && prior.onset_48k.is_none_or(|t| self.onset_48k == Some(t))
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Operator,
    Model,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Dispatch {
    Queued,
    Claimed,
    Accepted,
    Rejected,
    Expired,
    Cancelled,
    Revoked,
    Unconfirmed,
}
impl Dispatch {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "排队中",
            Self::Claimed => "已领取",
            Self::Accepted => "已受理",
            Self::Rejected => "未接受",
            Self::Expired => "指令过期",
            Self::Cancelled => "指令取消",
            Self::Revoked => "权限变更",
            Self::Unconfirmed => "受理未确认",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub receipt: i64,
    pub comment: Option<i64>,
    pub selected_ms: Option<i64>,
    pub selector: i64,
    pub method: Method,
    pub draft: Option<i64>,
    pub reviewer: Option<i64>,
    pub approved: Option<bool>,
    pub withdrawn: bool,
    pub dispatch: Dispatch,
    pub progress: Option<Report>,
    pub finished: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub show: i64,
    pub generation: i32,
    pub before: Option<i64>,
    pub more: bool,
    pub entries: Vec<Entry>,
}
impl Page {
    pub fn valid(&self) -> bool {
        if self.show <= 0
            || self.generation <= 0
            || self.entries.len() > PAGE
            || self.more && self.entries.len() != PAGE
        {
            return false;
        }
        let mut cursor = self.before;
        for e in &self.entries {
            if e.receipt <= 0
                || cursor.is_some_and(|n| n <= e.receipt)
                || e.selector <= 0
                || e.comment.is_some_and(|v| v <= 0)
                || e.reviewer.is_some_and(|v| v <= 0)
                || e.reviewer.is_some() != e.approved.is_some()
                || e.progress.is_some_and(|p| {
                    !p.valid()
                        || p.receipt != e.receipt
                        || e.finished != (p.stage == Stage::Finished)
                })
            {
                return false;
            }
            cursor = Some(e.receipt);
        }
        self.before.is_none_or(|n| n > 0)
    }
}

//! One short, visual-only presenter action on the live sample clock.
pub mod script;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Greet,
    Blink,
    Stop,
}
impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Greet => "打招呼",
            Self::Blink => "眨眼",
            Self::Stop => "结束动作",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub revision: u64,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Running,
    Completed,
    Stopped,
    Cancelled,
    Missed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub action: Action,
    pub revision: u64,
    pub phase: Phase,
    pub sample_48k: u64,
    pub duration_ms: u32,
    pub rendered_48k: Option<u64>,
    pub end_48k: Option<u64>,
}

impl Event {
    pub fn valid(self) -> bool {
        self.revision > 0
            && self.action != Action::Stop
            && (1..=120000).contains(&self.duration_ms)
            && self
                .rendered_48k
                .is_none_or(|at| at >= self.sample_48k && self.end_48k.is_none_or(|end| at <= end))
            && self.end_48k.is_none_or(|at| at >= self.sample_48k)
            && (self.phase == Phase::Running) == self.end_48k.is_none()
            && (self.phase != Phase::Completed || self.rendered_48k.is_some())
            && (self.phase != Phase::Missed || self.rendered_48k.is_none())
    }
    pub fn description(self) -> String {
        let label = match self.phase {
            Phase::Running => "进行中",
            Phase::Completed => "动作结束",
            Phase::Stopped => "手动结束",
            Phase::Cancelled => "已取消",
            Phase::Missed => "未收到动作画面",
        };
        let rendered = self
            .rendered_48k
            .map(|t| format!("首帧 {:.3} 秒", t as f64 / 48000.))
            .unwrap_or_else(|| "未确认首帧".into());
        format!(
            "{} · {label} · 开始 {:.3} 秒 · {rendered}",
            self.action.label(),
            self.sample_48k as f64 / 48000.
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub revision: u64,
    pub greet_ms: u32,
    pub blink: bool,
    pub pending: bool,
    pub last: Option<Event>,
}
impl Status {
    /// A chat reaction may fill an idle slot but never interrupt a presenter.
    pub fn allows_reaction(self, edit: Edit) -> bool {
        edit.action != Action::Stop
            && self.last.is_none_or(|e| e.phase != Phase::Running)
            && self.allows(edit)
    }

    pub fn allows(self, edit: Edit) -> bool {
        !self.pending
            && self.revision == edit.revision
            && match edit.action {
                Action::Greet => (1..=120000).contains(&self.greet_ms),
                Action::Blink => self.blink,
                Action::Stop => self.last.is_some_and(|e| e.phase == Phase::Running),
            }
    }
}

//! Only logical source coordinates and numeric observations may cross
//! the diagnostics boundary. No handles, names, frame data or driver errors.
mod peaks;
use super::Kind;
pub use peaks::{Interval, Peaks, Span};
use serde::{Deserialize, Serialize};

/// Categorize only explicit states. A start failure is not evidence that the
/// operator denied consent, so ambiguous errors remain "unavailable".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    Waiting,
    Hidden,
    Resizing,
    SizeMismatch,
    Timeout,
    Reconnecting,
    Closed,
    Permission,
    Unavailable,
}
impl Problem {
    pub fn label(self) -> &'static str {
        match self {
            Self::Waiting => "等待首帧",
            Self::Hidden => "窗口隐藏或最小化",
            Self::Resizing => "尺寸调整中",
            Self::SizeMismatch => "采集尺寸与已锁定尺寸不符",
            Self::Timeout => "采集超时",
            Self::Reconnecting => "原设备重连中",
            Self::Closed => "来源已关闭或断开",
            Self::Permission => "需要系统授权",
            Self::Unavailable => "来源不可用",
        }
    }
}

/// Sampled input content, before layer transforms and composition. Current
/// spans reset on a break in observation. Peaks cover this binding only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Content {
    pub changes: u64,
    pub repeated_updates: u64,
    pub near_black: bool,
    pub unchanged_ms: u64,
    pub black_ms: u64,
    pub longest_unchanged_ms: u64,
    pub longest_black_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reading {
    pub scene: u32,
    pub layer: u32,
    pub kind: Kind,
    pub elapsed_ms: u64,
    pub available: bool,
    pub problem: Option<Problem>,
    pub first_frame_ms: Option<u64>,
    pub width: u32,
    pub height: u32,
    pub polls: u64,
    pub available_polls: u64,
    pub updates: u64,
    pub updates_per_second_x10: Option<u32>,
    pub last_update_ms: Option<u64>,
    pub longest_poll_ms: u64,
    pub interruptions: u64,
    pub recoveries: u64,
    pub current_loss_ms: u64,
    pub longest_loss_ms: u64,
    pub resizes: u64,
    pub producer_changes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Content>,
}

impl Reading {
    pub fn label(self) -> String {
        let who = super::Loss {
            scene: self.scene,
            layer: self.layer,
            source: self.kind,
        }
        .description();
        if !self.available {
            let reason = self.problem.unwrap_or(Problem::Unavailable).label();
            return if self.first_frame_ms.is_some() {
                format!("{who} · {reason} · 中断 {} ms", self.current_loss_ms)
            } else {
                format!("{who} · {reason} · 尚无画面 {} ms", self.elapsed_ms)
            };
        }
        let rate = match self.updates_per_second_x10 {
            Some(n) => format!("更新 {:.1} 次/秒", f64::from(n) / 10.),
            None => "正在统计更新率".into(),
        };
        format!("{who} · {} × {} · {rate}", self.width, self.height)
    }
    pub fn summary(self) -> String {
        let mut line = format!(
            "可用 {}/{} 次 · 更新 {} 次 · 中断 {} 次 · 恢复 {} 次 · 最长中断 {} ms · 变更尺寸 {} 次 · 采集实例更换 {} 次",
            self.available_polls,
            self.polls,
            self.updates,
            self.interruptions,
            self.recoveries,
            self.longest_loss_ms,
            self.resizes,
            self.producer_changes
        );
        if let Some(c) = self.content {
            line.push_str(&format!(
                " · 取样变化 {} 次 · 最长未变 {} ms · 最长近黑 {} ms",
                c.changes, c.longest_unchanged_ms, c.longest_black_ms
            ));
        }
        line
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Start,
    Ready,
    Interrupted,
    Recovered,
    Minute,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub start_48k: u64,
    pub sample_48k: u64,
    pub change: Change,
    pub reading: Reading,
    pub suppressed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peaks: Option<Peaks>,
}
impl Event {
    pub fn description(self) -> String {
        let change = match self.change {
            Change::Start => "开始观察",
            Change::Ready => "首次可用",
            Change::Interrupted => "采集中断",
            Change::Recovered => "重新可用",
            Change::Minute => "分钟汇总",
            Change::End => "结束观察",
        };
        let mut line = format!(
            "{change} · 节目 {:.2} 秒 · {}",
            self.sample_48k as f64 / 48000.,
            self.reading.label()
        );
        if matches!(self.change, Change::Minute | Change::End) {
            line.push_str(" · ");
            line.push_str(&self.reading.summary());
            if self.suppressed > 0 {
                line.push_str(&format!(" · 已合并 {} 次变化", self.suppressed));
            }
        }
        line
    }
}

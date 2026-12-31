//! An attended approval can schedule one local recording in this session.
//! Directory names are private command data and never part of a receipt.
use crate::{
    canvas::Canvas,
    recording::{Container, Recording},
    scene::automation::Trigger,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Both endpoints are resolved local times. No schedule may roll forward
/// to another day or turn a missed start into an open-ended recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub start: Trigger,
    pub end: Trigger,
}
impl Window {
    pub fn valid(self) -> bool {
        super::publication::valid_window(self.start, self.end)
    }
    pub fn admits(self, now_ms: u64) -> bool {
        self.valid()
            && self.start.valid_fire(now_ms, false)
            && self.end.target_ms().is_some_and(|end| now_ms < end)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Skip {
    Missed,
    ClockChanged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Close {
    Deadline,
    ClockGuard,
    Operator,
    SessionEnd,
}

/// A separate capability keeps the earlier countdown wire format intact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Windows {
    pub revision: u64,
    pub pending: Option<Window>,
    pub skipped: Option<Skip>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Arm {
        expected: u64,
        after_run: u64,
        seconds: u32,
        recording: Recording,
        canonical: PathBuf,
    },
    Window {
        expected: u64,
        after_run: u64,
        window: Window,
        recording: Recording,
        canonical: PathBuf,
    },
    Cancel {
        expected: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub canvas: Option<Canvas>,
    pub container: Container,
    pub clean: bool,
    pub keep_recent: Option<u16>,
}
impl From<&Recording> for Target {
    fn from(r: &Recording) -> Self {
        Self {
            canvas: r.canvas,
            container: r.container,
            clean: r.clean,
            keep_recent: r.keep_recent,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub revision: u64,
    pub remaining_ms: Option<u64>,
    pub target: Option<Target>,
    pub declined: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    WindowArmed { window: Window },
    WindowStarted { window: Window, observed_ms: u64 },
    WindowSkipped { reason: Skip },
    WindowClosed { run: u64, reason: Close },
    Armed { seconds: u32 },
    Cancelled,
    Triggered,
    Declined,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub revision: u64,
    pub elapsed_ms: u64,
    pub action: Action,
}
impl Event {
    pub fn valid(self) -> bool {
        self.revision > 0
            && match self.action {
                Action::WindowArmed { window } => window.valid(),
                Action::WindowStarted {
                    window,
                    observed_ms,
                } => window.admits(observed_ms),
                Action::WindowClosed { run, .. } => run > 0,
                Action::Armed { seconds } => (1..=super::MAX_SECONDS).contains(&seconds),
                _ => true,
            }
    }

    pub fn description(self) -> String {
        let action = match self.action {
            Action::WindowArmed { window } => format!(
                "已安排录制时段 {} → {}",
                window.start.label(),
                window.end.label()
            ),
            Action::WindowStarted { window, .. } => {
                format!("已到开录时刻，等待关键帧 · {} 停录", window.end.label())
            }
            Action::WindowSkipped {
                reason: Skip::Missed,
            } => "已错过录制时段，未开录".into(),
            Action::WindowSkipped {
                reason: Skip::ClockChanged,
            } => "系统时钟已变化，未开录".into(),
            Action::WindowClosed { run, reason } => format!(
                "第 {run} 次录制 · {}",
                match reason {
                    Close::Deadline => "已到停录时刻，开始收尾",
                    Close::ClockGuard => "系统时钟异常，提前收尾",
                    Close::Operator => "已手动停录",
                    Close::SessionEnd => "本场结束，录制时段终止",
                }
            ),
            Action::Armed { seconds } => format!("已安排 {} 后开录", super::duration(seconds)),
            Action::Cancelled => "已取消定时开录".to_owned(),
            Action::Triggered => "已到时，等待录像关键帧".to_owned(),
            Action::Declined => "未能启动定时录像".to_owned(),
            Action::Ended => "本场结束，已撤销定时开录".to_owned(),
        };
        format!(
            "本场经过 {} ms · 第 {} 版 · {action}",
            self.elapsed_ms, self.revision
        )
    }
}

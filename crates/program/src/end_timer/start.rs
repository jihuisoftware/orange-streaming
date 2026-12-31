//! An attended approval can schedule one local recording in this session.
//! Directory names are private command data and never part of a receipt.
use crate::{
    canvas::Canvas,
    recording::{Container, Recording},
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
                Action::Armed { seconds } => (1..=super::MAX_SECONDS).contains(&seconds),
                _ => true,
            }
    }

    pub fn description(self) -> String {
        let action = match self.action {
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

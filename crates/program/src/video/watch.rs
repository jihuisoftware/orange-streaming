//! Per-session local picture checks. Only aggregate observations cross the
//! control, history and export boundaries.
use crate::canvas::Canvas;
use serde::{Deserialize, Serialize};

pub const WINDOWS: [u8; 4] = [3, 5, 10, 30];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Output {
    Landscape,
    Portrait,
    Recording,
}
impl Output {
    pub fn stream(canvas: Canvas) -> Self {
        match canvas {
            Canvas::Landscape => Self::Landscape,
            Canvas::Portrait => Self::Portrait,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Landscape => "横屏推流",
            Self::Portrait => "竖屏推流",
            Self::Recording => "录像",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Off,
    Black,
    Still,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Set {
        expected: u64,
        output: Output,
        mode: Mode,
        seconds: u8,
    },
    Acknowledge {
        expected: u64,
        output: Output,
        incident: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Off,
    Inactive,
    Covered,
    Clear,
    Watching,
    Alert,
    Acknowledged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lane {
    pub output: Output,
    pub mode: Mode,
    pub seconds: u8,
    pub phase: Phase,
    pub black: bool,
    pub elapsed_ms: u64,
    pub incidents: u64,
}
impl Lane {
    pub fn issue(&self) -> &'static str {
        if self.black {
            "疑似黑屏"
        } else {
            "画面静止"
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub revision: u64,
    pub lanes: Vec<Lane>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Opened,
    Acknowledged,
    Recovered,
    Interrupted,
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub output: Output,
    pub incident: u64,
    pub seconds: u8,
    pub black: bool,
    pub kind: Kind,
    pub since_48k: u64,
    pub at_48k: u64,
}
impl Event {
    pub fn valid(&self) -> bool {
        let minimum = u64::from(self.seconds) * 48000;
        self.incident > 0
            && WINDOWS.contains(&self.seconds)
            && self.at_48k.checked_sub(self.since_48k).is_some_and(|span| {
                if self.kind == Kind::Opened {
                    span == minimum
                } else {
                    span >= minimum
                }
            })
    }
    pub fn description(&self) -> String {
        let issue = if self.black {
            "疑似黑屏"
        } else {
            "画面静止"
        };
        let state = match self.kind {
            Kind::Opened => "提醒",
            Kind::Acknowledged => "已知晓",
            Kind::Recovered => "画面已变化",
            Kind::Interrupted => "检测暂停",
            Kind::Reset => "设置已更改",
        };
        format!(
            "{} #{} · {issue} · {state} · 节目 {:.2} 秒 · 开始于 {:.2} 秒 · 阈值 {} 秒",
            self.output.label(),
            self.incident,
            self.at_48k as f64 / 48000.,
            self.since_48k as f64 / 48000.,
            self.seconds
        )
    }
}

#[test]
fn exported_alerts_have_exact_boundaries_and_no_picture_fields() {
    let mut event = Event {
        output: Output::Portrait,
        incident: 1,
        seconds: 3,
        black: true,
        kind: Kind::Opened,
        since_48k: 1600,
        at_48k: 145600,
    };
    assert!(event.valid());
    let mut row = serde_json::to_value(event).unwrap();
    row["pixels"] = true.into();
    assert!(serde_json::from_value::<Event>(row).is_err());
    event.at_48k += 1;
    assert!(!event.valid());
    event.kind = Kind::Recovered;
    assert!(event.valid());
    event.seconds = 4;
    assert!(!event.valid());
}

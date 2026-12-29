//! Session-only silence warnings for the two programme output mixes.
//! No audio samples, device identifiers or endpoint details cross this API.
use serde::{Deserialize, Serialize};

pub const WINDOWS: [u8; 5] = [0, 3, 5, 10, 30];
pub const MAX_QUIET_PEAK: u16 = 32;
pub const RECOVERY_SAMPLES: u64 = 9600;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bus {
    Stream,
    Recording,
}

impl Bus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stream => "推流",
            Self::Recording => "录制",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Set {
        expected: u64,
        bus: Bus,
        seconds: u8,
    },
    Acknowledge {
        expected: u64,
        bus: Bus,
        incident: u64,
    },
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Off,
    Inactive,
    Muted,
    Audible,
    Quiet,
    Alert,
    Acknowledged,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lane {
    pub seconds: u8,
    pub phase: Phase,
    pub incidents: u64,
    pub elapsed_ms: u64,
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub revision: u64,
    pub stream: Lane,
    pub recording: Lane,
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
    pub bus: Bus,
    pub incident: u64,
    pub seconds: u8,
    pub kind: Kind,
    pub since_48k: u64,
    pub at_48k: u64,
}
impl Event {
    pub fn valid(&self) -> bool {
        let minimum = u64::from(self.seconds) * 48000;
        self.incident > 0
            && self.seconds > 0
            && WINDOWS.contains(&self.seconds)
            && self
                .at_48k
                .checked_sub(self.since_48k)
                .is_some_and(|span| match self.kind {
                    Kind::Opened => span == minimum,
                    Kind::Recovered => span >= minimum + RECOVERY_SAMPLES,
                    _ => span >= minimum,
                })
    }
    pub fn description(&self) -> String {
        let kind = match self.kind {
            Kind::Opened => "持续低电平",
            Kind::Acknowledged => "已知晓",
            Kind::Recovered => "声音已恢复",
            Kind::Interrupted => "检测暂停",
            Kind::Reset => "提醒设置已更改",
        };
        format!(
            "{}混音 #{} · {kind} · 节目 {:.2} 秒 · 开始于 {:.2} 秒 · 阈值 {} 秒",
            self.bus.label(),
            self.incident,
            self.at_48k as f64 / 48000.,
            self.since_48k as f64 / 48000.,
            self.seconds
        )
    }
}

#[test]
fn reject_unreachable_durations_and_untrusted_event_fields() {
    let e = Event {
        bus: Bus::Stream,
        incident: 1,
        seconds: 3,
        kind: Kind::Opened,
        since_48k: 1600,
        at_48k: 145600,
    };
    assert!(e.valid());
    assert!(
        !Event {
            kind: Kind::Recovered,
            ..e
        }
        .valid()
    );
    assert!(!Event { at_48k: 0, ..e }.valid());
    assert!(!Event { incident: 0, ..e }.valid());
    assert!(!Event { seconds: 0, ..e }.valid());
    let mut raw = serde_json::to_value(e).unwrap();
    raw["path"] = "private".into();
    assert!(serde_json::from_value::<Event>(raw).is_err());
}

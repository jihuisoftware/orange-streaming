//! One explicit scheduled route change in a running deferred studio session.
//! History contains only typed times, operations and one-based target numbers.
use crate::scene::automation::Trigger;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Enable,
    Stop,
}
impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Enable => "定时开推",
            Self::Stop => "定时停推",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Armed,
    Applied,
    Cancelled,
    Changed,
    ClockChanged,
    Missed,
    SafeStop,
    Ended,
}
impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Armed => "已安排",
            Self::Applied => "已执行",
            Self::Cancelled => "已取消",
            Self::Changed => "节目或录像状态变化，未开推",
            Self::ClockChanged => "系统时间变化，未开推",
            Self::Missed => "已过时，未开推",
            Self::SafeStop => "时钟异常或已过时，已按安排停推",
            Self::Ended => "本场已结束，未执行",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub revision: u64,
    pub action: Action,
    pub phase: Phase,
    pub at: Trigger,
    pub numbers: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_unix_ms: Option<u64>,
}
impl Event {
    pub fn valid(&self) -> bool {
        self.revision > 0
            && self.at.valid()
            && self.at.target_ms().is_some()
            && (1..=16).contains(&self.numbers.len())
            && self.numbers.iter().all(|n| (1..=16).contains(n))
            && self.numbers.windows(2).all(|p| p[0] < p[1])
            && match self.phase {
                Phase::Applied => self
                    .applied_unix_ms
                    .is_some_and(|t| self.at.valid_fire(t, false)),
                Phase::SafeStop => self.action == Action::Stop && self.applied_unix_ms.is_none(),
                Phase::Changed | Phase::Missed | Phase::ClockChanged => {
                    self.action == Action::Enable && self.applied_unix_ms.is_none()
                }
                _ => self.applied_unix_ms.is_none(),
            }
    }
    pub fn targets(&self) -> String {
        self.numbers
            .iter()
            .map(|n| format!("#{n}"))
            .collect::<Vec<_>>()
            .join("、")
    }
    pub fn description(&self) -> String {
        let delay = self
            .at
            .target_ms()
            .zip(self.applied_unix_ms)
            .map(|(target, actual)| format!(" · 执行偏差 +{} ms", actual.saturating_sub(target)))
            .unwrap_or_default();
        format!(
            "{} · 目标 {} · {} · {}{delay}",
            self.action.label(),
            self.targets(),
            self.at.label(),
            self.phase.label()
        )
    }
}

#[test]
fn exported_events_require_valid_targets_and_a_consistent_clock() {
    let event = Event {
        revision: 1,
        action: Action::Enable,
        phase: Phase::Applied,
        at: Trigger::AtTime {
            unix_seconds: 1800000000,
            offset_minutes: 480,
        },
        numbers: vec![1, 3],
        applied_unix_ms: Some(1800000000020),
    };
    assert!(event.valid() && event.description().contains("+20 ms"));
    for numbers in [vec![], vec![0], vec![1, 1], vec![4, 1], vec![17]] {
        assert!(
            !Event {
                numbers,
                ..event.clone()
            }
            .valid()
        );
    }
    assert!(
        !Event {
            applied_unix_ms: Some(1799999999999),
            ..event.clone()
        }
        .valid()
    );
    assert!(
        !Event {
            phase: Phase::SafeStop,
            applied_unix_ms: None,
            ..event.clone()
        }
        .valid()
    );
    let mut value = serde_json::to_value(&event).unwrap();
    value["server"] = "private".into();
    assert!(serde_json::from_value::<Event>(value).is_err());
}

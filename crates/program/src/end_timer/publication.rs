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
    StoppedEarly,
    Retimed {
        previous: Trigger,
        changed_unix_ms: u64,
    },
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
            Self::StoppedEarly => "已提前结束推流时段",
            Self::Retimed { .. } => "已修改停推时刻",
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
    /// The original end on a window start, or the original start on its stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_at: Option<Trigger>,
    pub numbers: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_unix_ms: Option<u64>,
}
pub fn valid_window(start: Trigger, end: Trigger) -> bool {
    start.valid()
        && end.valid()
        && start
            .target_ms()
            .zip(end.target_ms())
            .is_some_and(|(a, b)| a < b && b - a < crate::scene::automation::CLOCK_WINDOW_MS)
}
impl Event {
    pub fn window_stop(&self) -> bool {
        self.action == Action::Stop && self.paired_at.is_some()
    }
    pub fn window(&self) -> Option<(Trigger, Trigger)> {
        let other = self.paired_at?;
        Some(match self.action {
            Action::Enable => (self.at, other),
            Action::Stop => (other, self.at),
        })
    }
    pub fn valid(&self) -> bool {
        self.revision > 0
            && self.at.valid()
            && self.at.target_ms().is_some()
            && self.window().is_none_or(|(a, b)| valid_window(a, b))
            && (1..=16).contains(&self.numbers.len())
            && self.numbers.iter().all(|n| (1..=16).contains(n))
            && self.numbers.windows(2).all(|p| p[0] < p[1])
            && match self.phase {
                Phase::Retimed {
                    previous,
                    changed_unix_ms,
                } => {
                    self.applied_unix_ms.is_none()
                        && changed_unix_ms > 0
                        && self.window().is_some_and(|(start, end)| {
                            valid_window(start, previous)
                                && previous.upcoming(changed_unix_ms)
                                && end.upcoming(changed_unix_ms)
                                && previous.target_ms() != end.target_ms()
                                && (self.action == Action::Enable)
                                    == (start.target_ms() > Some(changed_unix_ms))
                        })
                }
                Phase::StoppedEarly => self.window_stop() && self.applied_unix_ms.is_none(),
                Phase::Cancelled => !self.window_stop() && self.applied_unix_ms.is_none(),
                Phase::Applied => self.applied_unix_ms.is_some_and(|t| {
                    self.at.valid_fire(t, false)
                        && (self.action != Action::Enable
                            || self
                                .paired_at
                                .and_then(Trigger::target_ms)
                                .is_none_or(|end| t < end))
                }),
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
        let time = self.window().map_or_else(
            || self.at.label(),
            |(start, end)| format!("{} 至 {}", start.label(), end.label()),
        );
        if let Phase::Retimed { previous, .. } = self.phase
            && let Some((_, end)) = self.window()
        {
            return format!(
                "{} · 目标 {} · 停推 {} → {} · 时段 #{}",
                self.phase.label(),
                self.targets(),
                previous.label(),
                end.label(),
                self.revision
            );
        }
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
            time,
            self.phase.label()
        )
    }
}

#[test]
fn a_window_never_accepts_a_start_at_its_cutoff_or_an_unprotected_live_route() {
    let at = |unix_seconds| Trigger::AtTime {
        unix_seconds,
        offset_minutes: 480,
    };
    let mut event = Event {
        revision: 7,
        action: Action::Enable,
        phase: Phase::Applied,
        at: at(1800000000),
        paired_at: Some(at(1800000001)),
        numbers: vec![1],
        applied_unix_ms: Some(1800000000999),
    };
    assert!(event.valid());
    event.applied_unix_ms = Some(1800000001000);
    assert!(!event.valid());
    event.action = Action::Stop;
    event.at = at(1800000001);
    event.paired_at = Some(at(1800000000));
    assert!(event.valid());
    event.applied_unix_ms = None;
    event.phase = Phase::Cancelled;
    assert!(!event.valid());
    event.phase = Phase::StoppedEarly;
    assert!(event.valid());
    assert!(!valid_window(at(1800000000), at(1800086400)));
    assert!(!valid_window(Trigger::After { seconds: 1 }, at(1800000000)));
}
#[test]
fn exported_events_require_valid_targets_and_a_consistent_clock() {
    let event = Event {
        revision: 1,
        paired_at: None,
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

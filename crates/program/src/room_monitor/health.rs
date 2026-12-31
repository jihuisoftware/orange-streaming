//! Only the reported incident and the packet clocks cross the room boundary.
//! Alert acknowledgements bind to the exact watch revision and incident.
use super::{Mode, Output, Recording, Report, Source, State};
use crate::{mix::silence, video::watch, viewing::Gap};
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Signal {
    Silence { bus: silence::Bus },
    Picture { output: watch::Output, black: bool },
}

impl Signal {
    pub fn label(self) -> &'static str {
        match self {
            Self::Silence {
                bus: silence::Bus::Stream,
            } => "推流无声",
            Self::Silence {
                bus: silence::Bus::Recording,
            } => "录像无声",
            Self::Picture {
                output: watch::Output::Landscape,
                black: true,
            } => "横屏推流疑似黑屏",
            Self::Picture {
                output: watch::Output::Portrait,
                black: true,
            } => "竖屏推流疑似黑屏",
            Self::Picture {
                output: watch::Output::Recording,
                black: true,
            } => "录像疑似黑屏",
            Self::Picture {
                output: watch::Output::Landscape,
                black: false,
            } => "横屏推流画面静止",
            Self::Picture {
                output: watch::Output::Portrait,
                black: false,
            } => "竖屏推流画面静止",
            Self::Picture {
                output: watch::Output::Recording,
                black: false,
            } => "录像画面静止",
        }
    }
    fn same_lane(self, other: Self) -> bool {
        match (self, other) {
            (Self::Silence { bus: a }, Self::Silence { bus: b }) => a == b,
            (Self::Picture { output: a, .. }, Self::Picture { output: b, .. }) => a == b,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alert {
    pub signal: Signal,
    pub revision: u64,
    pub incident: u64,
    pub elapsed_ms: u64,
    pub acknowledged: bool,
}

impl Alert {
    pub fn current(self, report: &Report, age_ms: u64) -> bool {
        if report.mode == Mode::External
            || report.source != Source::Publishing
            || !report
                .gate
                .is_some_and(|g| !g.pending && !g.active && !g.fallback)
        {
            return false;
        }
        match self.signal {
            Signal::Silence {
                bus: silence::Bus::Recording,
            }
            | Signal::Picture {
                output: watch::Output::Recording,
                ..
            } => report.recording == Recording::Active,
            Signal::Silence {
                bus: silence::Bus::Stream,
            } => report.outputs.iter().any(|d| d.sending(age_ms)),
            Signal::Picture { output, .. } => report.outputs.iter().any(|d| {
                d.sending(age_ms)
                    && d.canvas
                        .is_some_and(|canvas| watch::Output::stream(canvas) == output)
            }),
        }
    }

    pub fn matches(self, next: Self) -> bool {
        !self.acknowledged
            && !next.acknowledged
            && self.signal == next.signal
            && self.revision == next.revision
            && self.incident == next.incident
    }
}

impl Output {
    pub fn track_gap(&self, age_ms: u64) -> Option<Gap> {
        if self.state != State::Sending || self.connection <= 0 {
            return None;
        }
        self.tracks?.aged(age_ms).gap()
    }
}

impl Report {
    pub(super) fn valid_health(&self) -> bool {
        if self.outputs.iter().any(|d| {
            d.tracks.is_some_and(|t| {
                d.state != State::Sending || d.connection <= 0 || t.latest_ms() != d.age_ms
            })
        }) {
            return false;
        }
        let Some(alerts) = &self.alerts else {
            return true;
        };
        alerts.len() <= 5
            && alerts.iter().enumerate().all(|(n, a)| {
                a.incident != 0
                    && a.elapsed_ms >= 3000
                    && a.revision != u64::MAX
                    && !alerts[..n].iter().any(|b| a.signal.same_lane(b.signal))
            })
    }

    pub fn current_alerts(&self, age_ms: u64) -> impl Iterator<Item = Alert> + '_ {
        self.alerts
            .iter()
            .flatten()
            .copied()
            .filter(move |a| a.current(self, age_ms))
    }
}

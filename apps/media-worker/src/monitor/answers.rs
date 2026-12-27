//! Remember recent supervised answers even if an operator starts another
//! turn between two supervisor heartbeats. Never buffer the cue JSON here.
use orange_program::team::answers::{Report, Silence, Stage, WINDOW};
use serde_json::Value;
use std::collections::VecDeque;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Tracker {
    latest: u64,
    reports: VecDeque<Report>,
    stops: VecDeque<Silence>,
}
impl Tracker {
    pub(super) fn recent(&self) -> Vec<Report> {
        self.reports.iter().copied().collect()
    }

    pub(super) fn stops(&self) -> Vec<Silence> {
        self.stops.iter().copied().collect()
    }

    pub(super) fn observe(&mut self, event: &Value) {
        if let Some(raw) = event.get("team_silence") {
            if let Ok(stop) = serde_json::from_value::<Silence>(raw.clone())
                && self.reports.iter().any(|p| stop.confirms(*p))
                && !self.stops.iter().any(|s| s.receipt == stop.receipt)
            {
                self.stops.push_back(stop);
            }
            return;
        }
        if let Some(onset) = event.get("programme_onset") {
            if let Some(prior) = self.reports.back_mut()
                && onset["generation"] == prior.turn
                && prior.stage == Stage::Speaking
            {
                let next = Report {
                    onset_48k: onset["sample_48k"].as_u64(),
                    ..*prior
                };
                if next.follows(*prior) {
                    *prior = next;
                }
            }
            return;
        }
        let Some(cue) = event.get("cue") else { return };
        let Some(turn) = cue["generation"].as_u64().filter(|t| *t >= self.latest) else {
            return;
        };
        if turn > self.latest {
            self.latest = turn;
            if let Some(old) = self.reports.back_mut()
                && !old.stage.terminal()
            {
                old.stage = Stage::Cancelled;
            }
            let stamp = if let Some(receipt) = cue["team_reply"].as_i64() {
                (receipt, Stage::Synthesizing)
            } else if let Some(receipt) = cue["team_question"].as_i64() {
                (receipt, Stage::Thinking)
            } else {
                return;
            };
            let report = Report {
                receipt: stamp.0,
                turn,
                stage: stamp.1,
                start_48k: None,
                onset_48k: None,
                samples: None,
            };
            if !report.valid() {
                return;
            }
            if self.reports.len() >= WINDOW
                && let Some(old) = self.reports.pop_front()
            {
                self.stops.retain(|s| s.receipt != old.receipt);
            }
            self.reports.push_back(report);
        }
        let Some(prior) = self.reports.back_mut().filter(|r| r.turn == turn) else {
            return;
        };
        let Ok(stage) = serde_json::from_value::<Stage>(cue["state"].clone()) else {
            return;
        };
        let next = Report {
            stage,
            start_48k: cue["start_sample_48k"].as_u64().or(prior.start_48k),
            samples: cue["samples"].as_u64(),
            ..*prior
        };
        if next.follows(*prior) {
            *prior = next;
        }
    }
}

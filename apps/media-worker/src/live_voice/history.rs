//! Per-show window for the operator's local questions. Keep the stored
//! exchanges separate from the subset sent to the model and catalogue.
use super::{Exchange, Origin, State, Voice};
#[cfg(test)]
mod tests;
use orange_program::presenter::HISTORY_LIMIT;
use serde_json::{Value, json};

pub struct Typed {
    pub submitted: u64,
    pub context_revision: Option<u64>,
}

impl State {
    pub(super) fn limit(&self) -> usize {
        self.context_limit.map_or(HISTORY_LIMIT, usize::from)
    }
    pub(super) fn context(&self, origin: Origin) -> &[Exchange] {
        if origin != Origin::Operator {
            return &[];
        }
        &self.history[self.history.len().saturating_sub(self.limit())..]
    }
    fn update_limit(&mut self, expected: u64, limit: u8) -> Result<(), &'static str> {
        if self.memory_revision != expected
            || self.turn.is_some()
            || self.pending_stop.is_some()
            || !(1..=HISTORY_LIMIT).contains(&usize::from(limit))
        {
            return Err("dialogue context changed");
        }
        if self.limit() != usize::from(limit) {
            self.context_limit = Some(limit);
            self.preparation.reset();
            // Invalidate pending speech recognition and old text submissions.
            // Samples from two different settings cannot share a percentile.
            self.memory_revision += 1;
            self.context_revision += 1;
            self.timings = Default::default();
        }
        Ok(())
    }
}

impl Voice {
    pub fn set_context(&self, expected: u64, limit: u8) -> Result<(), &'static str> {
        let mut s = self.state.lock().expect("live voice");
        let old = s.limit();
        s.update_limit(expected, limit)?;
        if old != s.limit() {
            self.jobs.send_replace(None);
        }
        Ok(())
    }
    // The displayed window, request guard and last measurements come from
    // the same lock acquisition, including while another desk edits them.
    pub fn question_status(&self) -> (Value, Value, Value) {
        let s = self.state.lock().expect("live voice");
        let mut memory = json!({"revision":s.memory_revision,"turns":s.history.len(),"busy":s.turn.is_some(),
            "context_limit":s.limit(),"included_turns":s.context(Origin::Operator).len(),
            "can_change":s.turn.is_none() && s.pending_stop.is_none()});
        if !self.review_answers && !crate::supervisor::has_lease() {
            memory["preparation"] = s.preparation.status();
        }
        let typed =
            json!({"version":1,"context_revision":s.context_revision,"last":s.timings.text.last});
        (memory, typed, s.timings.speech.last.clone())
    }
}

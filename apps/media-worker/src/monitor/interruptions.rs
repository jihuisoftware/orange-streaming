//! Bounded, session-local interruption latency. Never retain speech text,
//! command payloads, reviewer names or device identifiers.
use serde_json::{Value, json};
use std::collections::VecDeque;

const LIMIT: usize = 30;

#[derive(Default)]
pub(super) struct Window {
    latest: u64,
    audible: VecDeque<u64>,
    silent: u64,
    last: Option<(u64, u64, bool)>,
}
impl Window {
    pub(super) fn observe(&mut self, stop: &Value) {
        let (Some(id), Some(us), Some(heard)) = (
            stop["generation"].as_u64(),
            stop["stop_us"].as_u64(),
            stop["had_audio"].as_bool(),
        ) else {
            return;
        };
        if id <= self.latest || stop["operator"] != true {
            return;
        }
        self.latest = id;
        self.last = Some((id, us, heard));
        if heard {
            if self.audible.len() == LIMIT {
                self.audible.pop_front();
            }
            self.audible.push_back(us);
        } else {
            self.silent = self.silent.saturating_add(1);
        }
    }

    pub(super) fn snapshot(&self) -> Value {
        let Some((generation, us, heard)) = self.last else {
            return Value::Null;
        };
        let mut times: Vec<_> = self.audible.iter().copied().collect();
        times.sort_unstable();
        let percentile = |p: usize| {
            times
                .len()
                .checked_mul(p)?
                .div_ceil(100)
                .checked_sub(1)
                .and_then(|index| times.get(index).copied())
        };
        json!({"generation":generation,"last_us":us,"had_audio":heard,"silent":self.silent,
            "audible":times.len(),"p50_us":percentile(50),"p95_us":percentile(95)})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interruption_window_keeps_only_the_latest_thirty_voiced_operator_stops() {
        let mut history = Window::default();
        let report = |generation: u64, stop_us: u64, heard: bool, operator: bool| {
            json!({
                "generation":generation,"stop_us":stop_us,"had_audio":heard,"operator":operator,"text":"private"
            })
        };
        history.observe(&report(1, 300, true, false));
        assert!(history.snapshot().is_null());
        history.observe(&report(2, 300, false, true));
        let empty = history.snapshot();
        assert_eq!(empty["silent"], 1);
        assert!(empty["p95_us"].is_null());
        for generation in 3..=33 {
            history.observe(&report(generation, (34 - generation) * 1000, true, true));
        }
        history.observe(&report(33, 999999, true, true));
        history.observe(&report(27, 0, false, true));
        history.observe(&report(34, 1, false, true));
        history.observe(&report(35, 7, true, false));
        let view = history.snapshot();
        assert_eq!(view["generation"], 34);
        assert_eq!(view["silent"], 2);
        assert_eq!(view["audible"], 30);
        assert_eq!(view["p50_us"], 15000);
        assert_eq!(view["p95_us"], 29000);
        assert!(!view.to_string().contains("private"));
    }
}

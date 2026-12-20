//! The audio clock reports onset only after the encoder has received
//! an audible role block. Keep a local, bounded window of numeric timings.
use orange_program::presenter::Dictation;
use serde_json::{Value, json};
use std::{collections::VecDeque, time::Instant};

pub struct Clock {
    pub id: u64,
    model: String,
    admitted: Instant,
    before_ms: u64,
    transcription_ms: u64,
    review: bool,
    clause_ms: Option<u64>,
    ready_ms: Option<u64>,
    removed_samples: usize,
}
impl Clock {
    pub fn start(id: u64, model: &str, request: Dictation, before_ms: u64) -> Self {
        Self {
            id,
            model: model.to_owned(),
            admitted: Instant::now(),
            before_ms,
            transcription_ms: request.transcribed_ms,
            review: request.review,
            clause_ms: None,
            ready_ms: None,
            removed_samples: 0,
        }
    }
}
#[derive(Default)]
pub struct Timings {
    model: String,
    recent: VecDeque<u64>,
    pub running: Option<Clock>,
    pub last: Value,
}
impl Timings {
    pub fn clause(&mut self, id: u64) {
        if let Some(c) = self
            .running
            .as_mut()
            .filter(|c| c.id == id && c.clause_ms.is_none())
        {
            c.clause_ms = Some(c.admitted.elapsed().as_millis() as u64);
        }
    }
    pub fn ready(&mut self, id: u64, removed: usize) {
        if let Some(c) = self
            .running
            .as_mut()
            .filter(|c| c.id == id && c.ready_ms.is_none())
        {
            c.ready_ms = Some(c.admitted.elapsed().as_millis() as u64);
            c.removed_samples = removed;
        }
    }
    pub fn audible(&mut self, id: u64, sample: u64) {
        if self.running.as_ref().is_none_or(|c| c.id != id) {
            return;
        }
        let clock = self.running.take().unwrap();
        let elapsed = clock.before_ms + clock.admitted.elapsed().as_millis() as u64;
        self.record(clock, elapsed);
        self.last["onset_sample_48k"] = sample.into();
    }
    fn record(&mut self, clock: Clock, elapsed: u64) {
        if self.model != clock.model {
            self.model = clock.model;
            self.recent.clear();
        }
        if !clock.review {
            if self.recent.len() == 30 {
                self.recent.pop_front();
            }
            self.recent.push_back(elapsed);
        }
        let mut ordered = self.recent.iter().copied().collect::<Vec<_>>();
        ordered.sort_unstable();
        let percentile = |p: usize| {
            ordered
                .get((ordered.len() * p).div_ceil(100).saturating_sub(1))
                .copied()
        };
        let synthesis = clock
            .ready_ms
            .zip(clock.clause_ms)
            .and_then(|(end, start)| end.checked_sub(start));
        let playback = clock
            .ready_ms
            .and_then(|ready| elapsed.checked_sub(clock.before_ms + ready));
        self.last = json!({"generation":clock.id,"reviewed":clock.review,
            "delivery_ms":clock.before_ms.saturating_sub(clock.transcription_ms),
            "first_clause_ms":clock.clause_ms,"synthesis_ms":synthesis,"playback_ms":playback,
            "trimmed_samples":clock.removed_samples,
            "transcription_ms":clock.transcription_ms,"onset_ms":elapsed,
            "direct_turns":ordered.len(),"p50_ms":percentile(50),"p95_ms":percentile(95)});
    }
}

#[test]
fn timings_are_once_per_generation_and_never_pool_reviews_or_different_models() {
    let make = |id, model: &str, review| Clock {
        id,
        model: model.into(),
        admitted: Instant::now(),
        before_ms: 100,
        transcription_ms: 80,
        clause_ms: None,
        ready_ms: None,
        removed_samples: 0,
        review,
    };
    let mut t = Timings {
        running: Some(make(1, "a", true)),
        ..Default::default()
    };
    t.audible(2, 1920);
    assert!(t.last.is_null());
    t.clause(1);
    t.ready(2, 3000);
    t.ready(1, 96);
    t.ready(1, 0);
    t.audible(1, 1920);
    assert_eq!(t.last["trimmed_samples"], 96);
    let sum: u64 = [
        "transcription_ms",
        "delivery_ms",
        "first_clause_ms",
        "synthesis_ms",
        "playback_ms",
    ]
    .iter()
    .map(|key| t.last[key].as_u64().unwrap())
    .sum();
    assert_eq!(t.last["onset_ms"], sum);
    assert_eq!(t.last["direct_turns"], 0);
    assert!(t.last["p95_ms"].is_null());
    t.audible(1, 1920);
    t.record(make(2, "a", false), 8000);
    for i in 1..=30 {
        t.record(make(i + 2, "a", false), i * 100);
    }
    t.record(make(33, "a", true), 20000);
    assert_eq!(t.last["direct_turns"], 30);
    assert_eq!(t.last["p50_ms"], 1500);
    assert_eq!(t.last["p95_ms"], 2900);
    t.record(make(34, "b", false), 3200);
    assert_eq!(t.last["direct_turns"], 1);
    assert_eq!(t.last["p95_ms"], 3200);
    assert!(!t.last.to_string().contains("model"));
}

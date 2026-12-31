//! The audio clock reports onset only after the encoder has received
//! an audible role block. Keep a local, bounded window of numeric timings.
use orange_program::presenter::Dictation;
use serde_json::{Value, json};
use std::{collections::VecDeque, time::Instant};

pub struct Clock {
    pub id: u64,
    pub context: Option<(usize, usize)>,
    pub prepared_ms: Option<u64>,
    model: String,
    admitted: Instant,
    before_ms: u64,
    transcription_ms: Option<u64>,
    draft_ms: Option<u64>,
    approved_ms: Option<u64>,
    review: bool,
    clause_ms: Option<u64>,
    ready_ms: Option<u64>,
    removed_samples: usize,
}
impl Clock {
    pub fn start(id: u64, model: &str, request: Dictation, before_ms: u64) -> Self {
        Self {
            id,
            context: None,
            prepared_ms: None,
            model: model.to_owned(),
            admitted: Instant::now(),
            before_ms,
            transcription_ms: Some(request.transcribed_ms),
            draft_ms: None,
            approved_ms: None,
            review: request.review,
            clause_ms: None,
            ready_ms: None,
            removed_samples: 0,
        }
    }
    // Arrival time is telemetry only. A clock jump must not cancel or
    // delay an otherwise valid typed question.
    pub fn text(
        id: u64,
        model: &str,
        review: bool,
        submitted: u64,
        now: Option<u64>,
    ) -> Option<Self> {
        let before_ms = now?.checked_sub(submitted)?;
        (before_ms <= 2000 && submitted != 0).then(|| Self {
            id,
            context: None,
            prepared_ms: None,
            model: model.to_owned(),
            review,
            before_ms,
            admitted: Instant::now(),
            transcription_ms: None,
            clause_ms: None,
            ready_ms: None,
            draft_ms: None,
            approved_ms: None,
            removed_samples: 0,
        })
    }
}
#[derive(Default)]
pub struct Timings {
    pub running: Option<Clock>,
    pub speech: Window,
    pub text: Window,
}
#[derive(Default)]
pub struct Window {
    model: String,
    recent: VecDeque<u64>,
    pub last: Value,
}
impl Timings {
    pub fn draft(&mut self, id: u64) {
        if let Some(c) = self
            .running
            .as_mut()
            .filter(|c| c.id == id && c.review && c.draft_ms.is_none())
        {
            c.draft_ms = Some(c.admitted.elapsed().as_millis() as u64);
        }
    }
    pub fn approved(&mut self, id: u64) {
        if let Some(c) = self
            .running
            .as_mut()
            .filter(|c| c.id == id && c.draft_ms.is_some() && c.approved_ms.is_none())
        {
            c.approved_ms = Some(c.admitted.elapsed().as_millis() as u64);
        }
    }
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
        self.record(clock, elapsed)["onset_sample_48k"] = sample.into();
    }
    fn record(&mut self, clock: Clock, elapsed: u64) -> &mut Value {
        let window = if clock.transcription_ms.is_some() {
            &mut self.speech
        } else {
            &mut self.text
        };
        window.record(clock, elapsed);
        &mut window.last
    }
}
impl Window {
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
        let review_ms = clock
            .approved_ms
            .zip(clock.draft_ms)
            .and_then(|(end, start)| end.checked_sub(start));
        let resume_ms = clock
            .clause_ms
            .zip(clock.approved_ms)
            .and_then(|(end, start)| end.checked_sub(start));
        self.last = json!({"generation":clock.id,"reviewed":clock.review,
            "preparation_ms":clock.prepared_ms,
            "context_limit":clock.context.map(|c|c.0),"context_turns":clock.context.map(|c|c.1),
            "draft_ms":clock.draft_ms,"review_ms":review_ms,"resume_ms":resume_ms,
            "delivery_ms":clock.before_ms.saturating_sub(clock.transcription_ms.unwrap_or_default()),
            "first_clause_ms":clock.clause_ms,"synthesis_ms":synthesis,"playback_ms":playback,
            "trimmed_samples":clock.removed_samples,
            "transcription_ms":clock.transcription_ms,"onset_ms":elapsed,
            "direct_turns":ordered.len(),"p50_ms":percentile(50),"p95_ms":percentile(95)});
    }
}

#[cfg(test)]
mod tests;

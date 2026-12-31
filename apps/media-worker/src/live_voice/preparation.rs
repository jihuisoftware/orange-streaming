//! Optional work in the idle gap after a completed direct answer. It uses
//! the existing cancellable model lane. The audio thread only queues a hint.
use super::{Dialogue, Host, Origin, Prompt, Reply, State, Voice};
use orange_program::presenter::{DEFAULT_FOLLOWUP_DELAY_MS, FOLLOWUP_DELAYS_MS};
use serde_json::{Value, json};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Armed {
        generation: u64,
        model: String,
    },
    Waiting {
        model: String,
        due: Instant,
    },
    Queued(String),
    Running,
    Ready {
        model: String,
        ms: u64,
    },
    Failed,
}
#[derive(Default)]
pub(super) struct Preparation {
    enabled: bool,
    phase: Phase,
    delay_ms: Option<u64>,
    skipped: u64,
    serial: u64,
    attempts: u64,
    completed: u64,
    cancelled: u64,
}

impl Preparation {
    fn delay(&self) -> u64 {
        self.delay_ms.unwrap_or(DEFAULT_FOLLOWUP_DELAY_MS)
    }
    pub(super) fn status(&self) -> Value {
        let phase = match self.phase {
            Phase::Idle | Phase::Armed { .. } => "idle",
            Phase::Waiting { .. } => "waiting",
            Phase::Queued(_) | Phase::Running => "working",
            Phase::Ready { .. } => "ready",
            Phase::Failed => "failed",
        };
        let ms = if let Phase::Ready { ms, .. } = self.phase {
            Some(ms)
        } else {
            None
        };
        let remaining = match self.phase {
            Phase::Waiting { due, .. } => {
                Some(due.saturating_duration_since(Instant::now()).as_millis() as u64)
            }
            _ => None,
        };
        let ticket = matches!(
            self.phase,
            Phase::Waiting { .. } | Phase::Queued(_) | Phase::Running
        )
        .then_some(self.serial);
        json!({"delay_ms":self.delay(),"remaining_ms":remaining,"skipped":self.skipped,
            "ticket":ticket,"enabled":self.enabled,"phase":phase,"elapsed_ms":ms,"attempts":self.attempts,"completed":self.completed,"cancelled":self.cancelled})
    }

    pub(super) fn reset(&mut self) {
        self.invalidate();
        self.enabled = false;
    }
    pub(super) fn invalidate(&mut self) {
        match self.phase {
            Phase::Waiting { .. } | Phase::Queued(_) => self.skipped += 1,
            Phase::Running => self.cancelled += 1,
            _ => {}
        }
        self.serial = self.serial.wrapping_add(1);
        self.phase = Phase::Idle;
    }

    pub(super) fn prior_ms(&self, prompt: &Prompt) -> Option<u64> {
        match (&self.phase, prompt) {
            (
                Phase::Ready { ms, model },
                Prompt::Ask {
                    model: next,
                    origin: Origin::Operator,
                    ..
                },
            ) if model == next => Some(*ms),
            _ => None,
        }
    }

    pub(super) fn arm(&mut self, id: u64, prompt: &Prompt) {
        if self.enabled
            && let Prompt::Ask {
                origin: Origin::Operator,
                model,
                ..
            } = prompt
        {
            self.phase = Phase::Armed {
                generation: id,
                model: model.clone(),
            };
        }
    }
    pub(super) fn queue(&mut self, id: u64, now: Instant) -> bool {
        if !matches!(self.phase,Phase::Armed{generation,..} if generation==id) {
            return false;
        }
        let Phase::Armed { model, .. } = std::mem::take(&mut self.phase) else {
            unreachable!()
        };
        self.phase = Phase::Waiting {
            model,
            due: now + Duration::from_millis(self.delay()),
        };
        true
    }

    // Only a delivered programme tick can start the request. No timer
    // thread, extra model slot or blocking wait in the audio path.
    pub(super) fn advance(&mut self, now: Instant, audible: bool) -> bool {
        let Phase::Waiting { due, .. } = self.phase else {
            return false;
        };
        if !audible {
            self.invalidate();
            return false;
        }
        if now < due {
            return false;
        }
        let Phase::Waiting { model, .. } = std::mem::take(&mut self.phase) else {
            unreachable!()
        };
        self.phase = Phase::Queued(model);
        true
    }
    fn skip(&mut self, ticket: u64) -> bool {
        if ticket != self.serial
            || !matches!(
                self.phase,
                Phase::Waiting { .. } | Phase::Queued(_) | Phase::Running
            )
        {
            return false;
        }
        self.invalidate();
        true
    }
    fn complete(&mut self, serial: u64, model: String, ms: u64, ok: bool) {
        if self.serial != serial || !matches!(self.phase, Phase::Running) {
            return;
        }
        self.phase = if ok {
            self.completed += 1;
            Phase::Ready { model, ms }
        } else {
            Phase::Failed
        };
    }
}

impl State {
    fn configure_preparation(
        &mut self,
        expected: u64,
        enabled: bool,
        delay_ms: Option<u64>,
    ) -> Result<(), &'static str> {
        if expected != self.memory_revision || self.turn.is_some() || self.pending_stop.is_some() {
            return Err("dialogue context changed");
        }
        let delay = delay_ms.unwrap_or_else(|| self.preparation.delay());
        if !FOLLOWUP_DELAYS_MS.contains(&delay) {
            return Err("dialogue context changed");
        }
        if enabled != self.preparation.enabled || delay != self.preparation.delay() {
            self.preparation.delay_ms = Some(delay);
            self.preparation.invalidate();
            self.preparation.enabled = enabled;
            self.memory_revision += 1;
            self.context_revision += 1;
            self.timings = Default::default();
        }
        Ok(())
    }
}

impl Voice {
    /// A delayed click must not stop work from another question.
    pub fn skip_followup(&self, ticket: u64) -> Result<(), &'static str> {
        let mut s = self.state.lock().expect("live voice");
        if !s.preparation.skip(ticket) {
            return Err("preparation changed");
        }
        self.jobs.send_replace(None);
        Ok(())
    }
    /// Yield when protected microphone capture is actually granted. No
    /// interruption receipt is needed for an idle, silent presenter.
    pub fn yield_for_question(&self, generation: u64) {
        let mut s = self.state.lock().expect("live voice");
        if self.generation.load(std::sync::atomic::Ordering::Acquire) == generation
            && s.turn.is_none()
        {
            let ticket = s.preparation.serial;
            if s.preparation.skip(ticket) {
                self.jobs.send_replace(None);
            }
        }
    }
    pub fn prepare_followups(
        &self,
        expected: u64,
        enabled: bool,
        delay_ms: Option<u64>,
    ) -> Result<(), &'static str> {
        if self.review_answers || crate::supervisor::has_lease() {
            return Err("dialogue context changed");
        }
        let mut s = self.state.lock().expect("live voice");
        let revision = s.memory_revision;
        s.configure_preparation(expected, enabled, delay_ms)?;
        if revision != s.memory_revision {
            self.jobs.send_replace(None);
        }
        Ok(())
    }
}

pub(super) fn run(
    state: &Mutex<State>,
    host: &Host,
    dialogue: &mut Dialogue,
    changed: impl Fn() -> bool,
) {
    let start = Instant::now();
    let (serial, model) = {
        let mut s = state.lock().expect("live voice");
        if changed() || s.turn.is_some() || s.pending_stop.is_some() || !s.preparation.enabled {
            return;
        }
        let Phase::Queued(model) = &s.preparation.phase else {
            return;
        };
        let model = model.clone();
        let presenter = orange_dialogue::Host {
            name: &host.character,
            profile: &host.profile,
        };
        if !dialogue.prepare_history(
            &model,
            presenter,
            s.context(Origin::Operator),
            &host.materials,
        ) {
            s.preparation.phase = Phase::Failed;
            return;
        }
        s.preparation.phase = Phase::Running;
        s.preparation.attempts += 1;
        (s.preparation.serial, model)
    };
    let ok = loop {
        // Never wait for the backend to finish before accepting a real turn.
        if changed() || start.elapsed() >= Duration::from_secs(30) {
            break false;
        }
        if let Some(result) = dialogue.poll() {
            break matches!(result,Reply::Warmed(actual) if actual==model);
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    dialogue.cancel();
    state.lock().expect("live voice").preparation.complete(
        serial,
        model,
        start.elapsed().as_millis() as u64,
        ok,
    );
}

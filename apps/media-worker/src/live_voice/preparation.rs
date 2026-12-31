//! Optional work in the idle gap after a completed direct answer. It uses
//! the existing cancellable model lane. The audio thread only queues a hint.
use super::{Dialogue, Host, Origin, Prompt, Reply, State, Voice};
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
    serial: u64,
    attempts: u64,
    completed: u64,
    cancelled: u64,
}

impl Preparation {
    pub(super) fn status(&self) -> Value {
        let phase = match self.phase {
            Phase::Idle | Phase::Armed { .. } => "idle",
            Phase::Queued(_) | Phase::Running => "working",
            Phase::Ready { .. } => "ready",
            Phase::Failed => "failed",
        };
        let ms = if let Phase::Ready { ms, .. } = self.phase {
            Some(ms)
        } else {
            None
        };
        json!({"enabled":self.enabled,"phase":phase,"elapsed_ms":ms,"attempts":self.attempts,"completed":self.completed,"cancelled":self.cancelled})
    }

    pub(super) fn reset(&mut self) {
        self.invalidate();
        self.enabled = false;
    }
    pub(super) fn invalidate(&mut self) {
        if matches!(self.phase, Phase::Running) {
            self.cancelled += 1;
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
    pub(super) fn queue(&mut self, id: u64) -> bool {
        if !matches!(self.phase,Phase::Armed{generation,..} if generation==id) {
            return false;
        }
        let Phase::Armed { model, .. } = std::mem::take(&mut self.phase) else {
            unreachable!()
        };
        self.phase = Phase::Queued(model);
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
    fn configure_preparation(&mut self, expected: u64, enabled: bool) -> Result<(), &'static str> {
        if expected != self.memory_revision || self.turn.is_some() || self.pending_stop.is_some() {
            return Err("dialogue context changed");
        }
        if enabled != self.preparation.enabled {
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
    pub fn prepare_followups(&self, expected: u64, enabled: bool) -> Result<(), &'static str> {
        if self.review_answers || crate::supervisor::has_lease() {
            return Err("dialogue context changed");
        }
        let mut s = self.state.lock().expect("live voice");
        s.configure_preparation(expected, enabled)?;
        if !enabled {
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

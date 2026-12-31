//! Apply input protection after latching the mix and before consuming PCM.
//! Muting never changes a device binding, the saved levels or route choices.
use super::{Levels, Mixer, Sources};
use orange_program::mix::input_mute::{
    Capture, Controller, Edit, Event, Input, Permit, Question, routed,
};
use std::time::{Duration, Instant};

#[cfg(any(windows, unix))]
pub(super) mod probe;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct State {
    pub(super) controller: Controller,
    release: Option<Instant>,
    issued: u64,
    question: Option<Hold>,
}

struct Hold {
    ticket: u64,
    since: Instant,
    started: bool,
    sample: Option<u64>,
}
impl State {
    pub(super) fn question(&self) -> Question {
        // A lost desktop cannot own the control indefinitely. Expiry
        // permits a manual release but never unmutes either programme send.
        self.question
            .as_ref()
            .filter(|q| q.since.elapsed() < Duration::from_secs(45))
            .map(|q| Question {
                ticket: q.ticket,
                sample_48k: q.sample,
            })
            .unwrap_or_default()
    }
    pub(super) fn finish(&mut self, through: u64) -> Option<Event> {
        let event = self.controller.finish(through)?;
        if let Some(hold) = &mut self.question
            && hold.started
            && hold.sample.is_none()
            && event.locks.holds(Input::Both)
        {
            hold.sample = Some(event.sample_48k);
        }
        Some(event)
    }
}
impl super::State {
    fn input_permit(&self, gate: Option<u64>) -> Option<Permit> {
        let gate = gate?;
        (!self.inputs.busy() && self.applied.is_some_and(|(v, _)| v == self.version)).then_some(
            Permit {
                mix: self.version,
                gate,
            },
        )
    }
}
impl Mixer {
    /// The caller already owns the scene and presenter permits. Check
    /// exclusivity before changing the current speaking turn.
    pub fn protect_question(
        &self,
        accept: impl FnOnce() -> Option<u64>,
    ) -> Result<(u64, u64), &'static str> {
        let mut state = self.state.lock().unwrap();
        let m = &mut state.mutes;
        if m.question().ticket != 0 {
            return Err("question input busy");
        }
        let ticket = m.issued.checked_add(1).ok_or("question input busy")?;
        let generation = accept().ok_or("cue changed")?;
        m.controller
            .request(Edit::Mute { input: Input::Both }, None)?;
        m.release = None;
        m.issued = ticket;
        m.question = Some(Hold {
            ticket,
            since: Instant::now(),
            started: false,
            sample: None,
        });
        Ok((generation, ticket))
    }
    pub fn finish_question(&self, ticket: u64) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.mutes.question.as_ref().is_none_or(|q| q.ticket != ticket) {
            return false;
        }
        s.mutes.question = None;
        true
    }
    pub fn input_mute(&self, edit: Edit, gate: Option<u64>) -> Result<(), &'static str> {
        let mut s = self.state.lock().unwrap();
        if !matches!(edit, Edit::Mute { .. }) && s.mutes.question().ticket != 0 {
            return Err("question input busy");
        }
        if let Edit::TimedMicrophone(t) = edit
            && (Capture::current(&s.mic) != Some(t.capture) || !routed(&s.levels) || s.disconnect)
        {
            return Err("input mute changed");
        }
        let permit = s.input_permit(gate);
        s.mutes.controller.request(edit, permit)?;
        match edit {
            Edit::Mute { .. } => s.mutes.release = None,
            Edit::Release { .. } | Edit::TimedMicrophone(_) => {
                s.mutes.release.get_or_insert_with(Instant::now);
            }
        }
        Ok(())
    }
}
impl Sources<'_> {
    pub fn input_release_gate(
        &mut self,
        standby: &crate::standby::Standby,
        frame: crate::standby::Frame,
    ) {
        if !frame.active {
            self.input_gate = standby
                .permit()
                .ok()
                .map(|p| p.revision())
                .filter(|v| *v == frame.revision());
        }
    }
    fn mic_capture(&self) -> Option<Capture> {
        // Clearing buffered speech on release briefly resets the level
        // meter. A reconnect, unlike that flush, changes this identity.
        let h = self.mic.as_ref()?.as_ref().ok()?.health();
        if !h.signal_live {
            return None;
        }
        Some(Capture {
            signal_breaks: h.signal_breaks,
            instance: h.instance?,
            reconnects: h.reconnects,
        })
    }
    pub(super) fn lock_inputs<const N: usize>(
        &mut self,
        sample: u64,
        version: u64,
        raw: Levels,
    ) -> (Levels, Option<Capture>) {
        let mut s = self.mixer.state.lock().unwrap();
        let fresh = s
            .mutes
            .release
            .take()
            .is_some_and(|at| at.elapsed() < Duration::from_secs(3));
        let permit = s
            .input_permit(self.input_gate.take())
            .filter(|p| p.mix == version);
        if let Some(q) = &mut s.mutes.question {
            q.started = true;
        }
        let controller = &mut s.mutes.controller;
        let capture = if controller.needs_capture() && routed(&raw) {
            self.mic_capture()
        } else {
            None
        };
        let locks = controller.begin_block(
            sample..sample.saturating_add(N as u64),
            permit,
            fresh,
            capture,
            Instant::now(),
        );
        (locks.apply(raw), controller.timed_capture())
    }
    pub(super) fn recheck_mic(&self, sample: u64, expected: Capture, levels: Levels) -> Levels {
        let observed = self.mic_capture();
        if observed == Some(expected) {
            return levels;
        }
        self.mixer
            .state
            .lock()
            .unwrap()
            .mutes
            .controller
            .check_capture(sample, observed)
            .map_or(levels, |locks| locks.apply(levels))
    }
}

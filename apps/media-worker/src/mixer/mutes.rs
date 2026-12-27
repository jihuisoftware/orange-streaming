//! Apply input protection after latching the mix and before consuming PCM.
//! Muting never changes a device binding, the saved levels or route choices.
use super::{Levels, Mixer, Sources};
use orange_program::mix::input_mute::{Controller, Edit, Permit};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct State {
    pub(super) controller: Controller,
    release: Option<Instant>,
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
    pub fn input_mute(&self, edit: Edit, gate: Option<u64>) -> Result<(), &'static str> {
        let mut s = self.state.lock().unwrap();
        let permit = s.input_permit(gate);
        s.mutes.controller.request(edit, permit)?;
        match edit {
            Edit::Mute { .. } => s.mutes.release = None,
            Edit::Release { .. } => {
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
    pub(super) fn lock_inputs(&mut self, sample: u64, version: u64, raw: Levels) -> Levels {
        let mut s = self.mixer.state.lock().unwrap();
        let fresh = s
            .mutes
            .release
            .take()
            .is_some_and(|at| at.elapsed() < Duration::from_secs(3));
        let permit = s
            .input_permit(self.input_gate.take())
            .filter(|p| fresh && p.mix == version);
        s.mutes.controller.begin(sample, permit).apply(raw)
    }
}

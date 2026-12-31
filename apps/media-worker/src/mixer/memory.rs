//! Memories never leave the worker session as commands or stored profiles.
//! Device turnover invalidates both slots before they can be reused.
use super::{Mixer, State};
use orange_program::mix::{
    input_mute::Capture,
    memory::{Action, Edit, Receipt, Status},
};
use serde_json::{Value, json};

const CHANGED: &str = "mixer memory changed";

impl State {
    fn check_memory(&self, edit: Edit, gate: u64) -> Result<(), &'static str> {
        let locks = self.mutes.controller.status();
        if edit.gate != gate
            || edit.mix != self.version
            || edit.revision != self.memory.revision
            || edit.locks != locks.revision()
            || !self.memory_status().ready
        {
            return Err(CHANGED);
        }
        Ok(())
    }

    fn recall_target(&self, edit: Edit) -> Result<super::Levels, &'static str> {
        self.memory
            .stored(edit.slot, self.levels.mute_all)
            .filter(|target| *target != self.levels)
            .ok_or(CHANGED)
    }

    pub(super) fn memory_status(&self) -> Status {
        let locks = self.mutes.controller.status();
        let ready = self
            .applied
            .is_some_and(|(version, _)| version == self.version)
            && !self.inputs.busy()
            && !locks.pending
            && locks.through_48k > 0
            && self.mutes.question().ticket == 0
            && self
                .mutes
                .controller
                .remaining_ms(std::time::Instant::now())
                .is_none()
            && [&self.mic, &self.system]
                .into_iter()
                .all(|v| v.is_null() || Capture::current(v).is_some());
        Status {
            ready,
            ..self.memory
        }
    }

    pub(super) fn check_memory_inputs(&mut self, mic: &Value, system: &Value) {
        if self.memory.slots.iter().all(Option::is_none) {
            return;
        }
        if [(&self.mic, mic), (&self.system, system)]
            .into_iter()
            .any(|(old, new)| {
                old.is_null() != new.is_null() || Capture::current(old) != Capture::current(new)
            })
        {
            self.memory.slots = [None; 2];
            self.memory.revision = self.memory.revision.saturating_add(1);
        }
    }
}

impl Mixer {
    pub fn check_take(&self, edit: Edit, gate: u64) -> Result<(), &'static str> {
        if edit.action != Action::Recall {
            return Err(CHANGED);
        }
        let s = self.state.lock().unwrap();
        s.check_memory(edit, gate)?;
        s.recall_target(edit)?;
        Ok(())
    }

    pub fn memory(&self, edit: Edit, gate: u64) -> Result<u64, &'static str> {
        self.commit_memory(&mut self.state.lock().unwrap(), edit, gate)
    }

    fn commit_memory(&self, s: &mut State, edit: Edit, gate: u64) -> Result<u64, &'static str> {
        s.check_memory(edit, gate)?;
        let locks = s.mutes.controller.status();
        let revision = edit.revision.checked_add(1).ok_or(CHANGED)?;
        let i = edit.slot.index();
        match edit.action {
            Action::Store => {
                let mut levels = s.levels;
                levels.mute_all = false;
                s.memory.slots[i] = Some(levels);
            }
            Action::Recall => {
                let levels = s.recall_target(edit)?;
                s.version = s.version.checked_add(1).ok_or(CHANGED)?;
                s.levels = levels;
            }
            Action::Clear => {
                s.memory.slots[i].take().ok_or(CHANGED)?;
            }
        }
        s.memory.revision = revision;
        let receipt = Receipt {
            action: edit.action,
            slot: edit.slot,
            revision,
            mix: s.version,
            through_48k: locks.through_48k,
        };
        if let Some(history) = &self.history {
            history.observe(&json!({"mix_memory_event":receipt}));
        }
        Ok(revision)
    }
}

impl super::Sources<'_> {
    /// The scene has passed its final source checks. Commit and latch the
    /// recalled settings under the same lock so later edits wait one block.
    pub fn recall_for_take(
        &mut self,
        edit: Edit,
        gate: u64,
        sample: u64,
    ) -> Result<super::Levels, &'static str> {
        let mut s = self.mixer.state.lock().unwrap();
        if edit.action != Action::Recall || s.mutes.controller.status().through_48k != sample {
            return Err(CHANGED);
        }
        self.mixer.commit_memory(&mut s, edit, gate)?;
        self.frame = Some((s.version, s.levels, s.disconnect));
        Ok(s.levels)
    }
}

#[cfg(test)]
mod tests;

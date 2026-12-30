//! Only the running worker owns these shots. The scene bank is discarded
//! on a new visit, including a return to a previously seen scene.
use super::{CHANGED, State, Switcher};
use orange_program::scene::live_layers::{
    Edit,
    placement::memory::{Action, Bank, Request, Shot},
};

impl Switcher {
    pub(in crate::scenes) fn layout_memories(s: &State) -> &Bank {
        &s.levels.placement.memories
    }

    pub(crate) fn layout_memory(&self, request: Request, gate: u64) -> Result<u64, &'static str> {
        let mut s = self.state.lock().unwrap();
        let index = usize::from(request.slot);
        let bank = Self::layout_memories(&s);
        if !Self::can_adjust(&s, request.version, request.gate, Some(gate))
            || s.levels.pending()
            || s.levels.revision != request.mix_revision
            || s.levels.placement.revision != request.revision
            || bank.revision != request.memory_revision
        {
            return Err(CHANGED);
        }
        let saved = bank.slots.get(index).ok_or("invalid placement")?;
        let scene = &s.active.as_ref().ok_or(CHANGED)?.0;
        let current = Shot::capture(
            &self.placement_status(&s, scene),
            &self.layer_status(&s, scene),
        )
        .ok_or(CHANGED)?;
        let replacement = match request.operation {
            Action::Save if saved.is_none() => Some(current),
            Action::Replace if saved.is_some() && saved.as_ref() != Some(&current) => Some(current),
            Action::Clear if saved.is_some() => None,
            Action::Recall { .. } => {
                let edit = saved
                    .as_ref()
                    .and_then(|shot| shot.recall(&current, request))
                    .ok_or(CHANGED)?;
                // Keep both revision checks and queueing under one lock.
                // A fade-only recall must not invent a position change.
                if edit.changes.is_empty() {
                    self.queue_levels(
                        &mut s,
                        Edit {
                            version: edit.version,
                            gate: edit.gate,
                            revision: edit.mix_revision,
                            fade_ms: edit.duration_ms,
                            changes: edit.levels,
                        },
                        gate,
                    )?;
                } else {
                    self.queue_placement(&mut s, edit, gate)?;
                }
                return Ok(request.memory_revision);
            }
            _ => return Err(CHANGED),
        };
        let revision = bank.revision.checked_add(1).ok_or(CHANGED)?;
        let bank = &mut s.levels.placement.memories;
        bank.slots[index] = replacement;
        bank.revision = revision;
        Ok(revision)
    }
}

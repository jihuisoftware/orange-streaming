//! One isolated decoder per staged jump. A normal transport edit, take,
//! standby or unconfirmed timeout always leaves the current player intact.
use super::{ImageStore, Input, Prepared, State, Switcher};
use orange_capture::player::Cue;
use orange_program::scene::media::cue::{
    Action, Edit, Event, Outcome, Phase, Slot, Status, Target,
};

const CHANGED: &str = "media cue changed";
const UNAVAILABLE: &str = "media cue unavailable";
const PREPARE: u64 = 15 * 48_000;
const HOLD: u64 = 90 * 48_000;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Bank {
    pub(super) status: Status,
    decoder: Option<Box<Cue>>,
    retiring: orange_capture::player::CueRetirement,
    action: Option<Action>,
}

impl Bank {
    fn release(&mut self) {
        if let Some(decoder) = self.decoder.take() {
            self.retiring = decoder.retirement();
        }
        self.action = None;
    }
    pub(super) fn new_visit(&mut self) {
        self.release();
        self.status = Status::default();
    }
    pub(super) fn pending(&self) -> bool {
        self.action.is_some()
    }
    fn finish(&mut self, target: Target, sample: u64, outcome: Outcome) -> Event {
        let event = Event {
            target,
            revision: self.status.revision,
            sample_48k: sample,
            outcome,
        };
        self.status.last = Some(event);
        self.status.slot = None;
        self.release();
        event
    }
}

fn same_visit(s: &State, target: Target, gate: Option<u64>) -> bool {
    Some(target.gate) == gate
        && target.version == s.version
        && target.media_revision == s.media_revision
        && s.active.is_some()
        && s.pending.is_none()
        && s.applying.is_none()
        && !s.playlist.stopping()
        && s.command.is_none()
}

impl Switcher {
    pub(crate) fn edit_media_cue(&self, edit: Edit, gate: u64) -> Result<u64, &'static str> {
        let mut s = self.state.lock().unwrap();
        let target = edit.target;
        let at = s.automation.clock;
        if !same_visit(&s, target, Some(gate))
            || s.cue.pending()
            || edit.revision != s.cue.status.revision
        {
            return Err(CHANGED);
        }
        let revision = edit.revision.checked_add(1).ok_or(CHANGED)?;
        match edit.action {
            Action::Prepare => {
                if s.cue.status.slot.is_some() {
                    return Err(CHANGED);
                }
                let layer = s
                    .active
                    .as_ref()
                    .ok_or(CHANGED)?
                    .0
                    .layers
                    .iter()
                    .find(|l| l.id == target.layer && !l.locked)
                    .ok_or(CHANGED)?;
                let Input::Media { clip } = &layer.input else {
                    return Err(CHANGED);
                };
                let live = s
                    .media
                    .iter()
                    .find(|p| p.layer == target.layer && p.error.is_none())
                    .ok_or(CHANGED)?;
                let pos = target.source_ms.checked_mul(48).ok_or(CHANGED)?;
                if !live.source_range().is_some_and(|r| r.contains(&pos)) {
                    return Err(CHANGED);
                }
                if s.cue.retiring.busy() {
                    return Err("media cue retiring");
                }
                let root = crate::user_data().map_err(|_| UNAVAILABLE)?;
                let decoder = Cue::prepare(&ImageStore::new(&root), clip, &self.profile, live, pos)
                    .map_err(|_| UNAVAILABLE)?;
                s.cue.decoder = Some(Box::new(decoder));
                s.cue.status.slot = Some(Slot {
                    target,
                    phase: Phase::Preparing,
                    expires_48k: at.saturating_add(PREPARE),
                });
            }
            action => {
                let slot = s.cue.status.slot.as_mut().ok_or(CHANGED)?;
                if slot.target != target
                    || at >= slot.expires_48k
                    || (action != Action::Discard && slot.phase != Phase::Ready)
                {
                    return Err(CHANGED);
                }
                slot.phase = Phase::Queued;
                s.cue.action = Some(action);
            }
        }
        s.cue.status.revision = revision;
        Ok(revision)
    }

    // Called after selecting the take and checking both sets of capture
    // inputs, before either layout mixes audio or samples this frame.
    pub(crate) fn advance_media_cue(&self, current: &mut Prepared, sample: u64, gate: Option<u64>) {
        let mut s = self.state.lock().unwrap();
        let Some(slot) = s.cue.status.slot else {
            return;
        };
        let outcome = if !same_visit(&s, slot.target, gate) {
            Outcome::Changed
        } else if sample >= slot.expires_48k {
            Outcome::Expired
        } else if let Some(action) = s.cue.action {
            if action == Action::Discard {
                Outcome::Discarded
            } else if let Some(revision) = s.media_revision.checked_add(1)
                && let Some(cue) = s.cue.decoder.take()
                && cue
                    .activate(&mut current.players, action == Action::Hold)
                    .is_ok()
            {
                s.media_revision = revision;
                if action == Action::Hold {
                    Outcome::Held
                } else {
                    Outcome::Playing
                }
            } else {
                Outcome::Failed
            }
        } else if slot.phase == Phase::Preparing {
            match s
                .cue
                .decoder
                .as_mut()
                .ok_or(UNAVAILABLE)
                .and_then(|c| c.ready())
            {
                Ok(true) => {
                    s.cue.status.slot = Some(Slot {
                        phase: Phase::Ready,
                        expires_48k: sample.saturating_add(HOLD),
                        ..slot
                    });
                    return;
                }
                Ok(false) => return,
                Err(_) => Outcome::Failed,
            }
        } else {
            return;
        };
        let event = s.cue.finish(slot.target, sample, outcome);
        drop(s);
        if let Some(history) = &self.reporter {
            history.observe(&serde_json::json!({"media_cue_event":event}));
        }
    }
}

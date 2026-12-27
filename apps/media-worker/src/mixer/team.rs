//! A supervised cue is acknowledged by telemetry after the programme block
//! has been submitted. A socket or pipe write alone cannot confirm a fade.
use super::Mixer;
use orange_program::{
    mix::media_fade::{Block, Controller, Event, Outcome, Scheduled},
    team::media_fade::{Edit, Reading, Receipt},
};

#[cfg(test)]
mod tests;

struct Pending {
    id: i64,
    edit: Edit,
    expires: u64,
}
#[derive(Default)]
pub(super) struct Fades {
    pub(super) controller: Controller,
    pending: Option<Pending>,
    waiting: Option<Receipt>,
    published: Option<Reading>,
}

impl Fades {
    fn available(&self, id: i64, edit: Edit) -> bool {
        let Some(current) = self.published else {
            return false;
        };
        id > 0
            && edit.valid()
            && self.pending.is_none()
            && self.waiting.is_none()
            && edit.revision == current.revision
            && edit.scene_revision == current.scene_revision
            && edit.revision == self.controller.snapshot().revision
            && current.last.is_none_or(|r| r.id < id)
    }
    fn start_return(&mut self, id: i64, edit: Edit, sample: u64) -> bool {
        if !edit.valid_return()
            || !self.available(id, edit)
            || self
                .published
                .is_none_or(|r| r.remaining_ms != 0 || r.through_48k > sample)
        {
            return false;
        }
        let gate = edit.scene_revision + 1;
        let local = orange_program::mix::media_fade::Edit {
            gate,
            ..edit.local()
        };
        if !self.controller.return_stream(local, gate) {
            return false;
        }
        self.waiting = Some(Receipt {
            id,
            edit,
            sample_48k: sample,
            from: Some(0),
        });
        true
    }
    fn queue(&mut self, id: i64, edit: Edit, expires: u64) -> bool {
        if !self.available(id, edit) {
            return false;
        }
        self.pending = Some(Pending { id, edit, expires });
        true
    }
    pub(super) fn advance<const N: usize>(
        &mut self,
        sample: u64,
        gate: Option<u64>,
        cue: Option<Scheduled>,
    ) -> (Block, [Option<Event>; 2]) {
        let pending = self.pending.take();
        let admitted = pending.as_ref().is_some_and(|p| {
            Some(p.edit.scene_revision) == gate
                && crate::supervisor::allows_command(p.expires)
                && self
                    .controller
                    .request(p.edit.local(), p.edit.scene_revision)
                    .is_ok()
        });
        let (block, events) = self.controller.advance_with::<N>(sample, gate, cue);
        if let Some(p) = pending {
            let from = events[0]
                .filter(|e| admitted && e.outcome == Outcome::Applied)
                .map(|e| e.from[0]);
            self.waiting = Some(Receipt {
                id: p.id,
                edit: p.edit,
                sample_48k: sample,
                from,
            });
        }
        (block, events)
    }
    fn publish(&mut self, scene_revision: u64, through_48k: u64) {
        let status = self.controller.snapshot();
        let lane = status.lanes[0];
        let last = self
            .waiting
            .take()
            .or_else(|| self.published.and_then(|v| v.last));
        self.published = Some(Reading {
            scene_revision,
            through_48k,
            revision: status.revision,
            current: lane.current,
            target: lane.target,
            remaining_ms: lane.remaining_ms,
            pending: false,
            last,
        });
    }
    fn reading(&self) -> Option<Reading> {
        let mut r = self.published?;
        r.pending = self.pending.is_some() || self.waiting.is_some();
        Some(r)
    }
}
impl Mixer {
    pub(crate) fn start_team_return(
        &self,
        request: crate::standby::MediaReturn,
        sample: u64,
    ) -> bool {
        crate::supervisor::allows_command(request.expires)
            && self
                .media_fade
                .lock()
                .unwrap()
                .start_return(request.id, request.edit, sample)
    }
    pub(crate) fn team_fade(&self, id: i64, edit: Edit, expires: u64) -> bool {
        self.media_fade.lock().unwrap().queue(id, edit, expires)
    }
    pub(crate) fn publish_team_fade(&self, scene_revision: u64, through_48k: u64) {
        self.media_fade
            .lock()
            .unwrap()
            .publish(scene_revision, through_48k);
    }
    pub(crate) fn team_level(&self) -> Option<Reading> {
        self.media_fade.lock().unwrap().reading()
    }
}

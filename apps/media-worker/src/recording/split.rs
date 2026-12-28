//! Tag a future keyframe at admission. A slow disk must not allow a
//! keyframe that was already in the queue to satisfy a new request.
use super::{Job, Progress, Recorder};
use orange_program::recording::split::{Phase, Request, Status};

impl Progress {
    pub(super) fn split_status(&self, recording: bool) -> Status {
        Status {
            ready: recording
                && self.parts > 0
                && self.parts < u32::MAX
                && self.has_audio
                && self.mark_position().is_some()
                && !self.split.busy(),
            ..self.split
        }
    }
    pub(super) fn claim_split(&mut self) -> Option<u32> {
        if self.split.phase == Phase::Waiting && self.split.from_part == self.parts {
            self.split.phase = Phase::Queued;
            return Some(self.parts);
        }
        None
    }
    pub(super) fn new_part(&mut self, sequence: u32, manual: bool) {
        if manual && self.failure.is_none() {
            self.split.phase = Phase::Sealing;
        } else if matches!(self.split.phase, Phase::Waiting | Phase::Queued)
            && self.split.from_part < sequence
        {
            // A scheduled rollover already in the queue won the race.
            self.split.phase = Phase::Superseded;
        }
        self.has_audio = false;
    }
}

impl Job {
    pub(super) fn cancel_wait(&self) {
        let mut p = self.shared.progress.lock().unwrap();
        if p.split.phase == Phase::Waiting {
            p.split.phase = Phase::Cancelled;
            drop(p);
            self.shared.event("recording_split_cancelled");
        }
    }
}

impl Recorder {
    pub fn split(&self, request: Request) -> Result<u64, &'static str> {
        let guard = self.job.lock().unwrap();
        Self::check(guard.as_ref(), Some(request.run))?;
        let job = guard
            .as_ref()
            .filter(|j| j.tx.is_some() && !j.paused && !j.thread.is_finished())
            .ok_or("recording inactive")?;
        let mut p = job.shared.progress.lock().unwrap();
        if request.part != p.parts
            || request.part == 0
            || request.revision != p.split.revision
            || request.keep_recent != job.spec.keep_recent
            || p.failure.is_some()
            || p.pending_pauses != 0
            || p.pending_boundaries != 0
            || !p.writing
        {
            return Err("recording split changed");
        }
        let revision = request
            .revision
            .checked_add(1)
            .ok_or("recording split limit")?;
        let (phase, event) = if request.cancel && p.split.phase == Phase::Waiting {
            (Phase::Cancelled, "recording_split_cancelled")
        } else if !request.cancel && p.split_status(true).ready {
            (Phase::Waiting, "recording_split_requested")
        } else {
            return Err("recording split unavailable");
        };
        p.split = Status {
            phase,
            revision,
            from_part: request.part,
            ready: false,
        };
        drop(p);
        job.shared.event(event);
        Ok(revision)
    }
}

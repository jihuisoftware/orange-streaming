//! Tag a future keyframe at admission. A slow disk must not allow a
//! keyframe that was already in the queue to satisfy a new request.
use super::{Job, Progress, Recorder};
use orange_program::recording::split::{Phase, Relocate, Request, Status};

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
        self.request_part(request, None)
    }
    pub fn relocate(&self, edit: Relocate) -> Result<u64, &'static str> {
        if edit.split.cancel {
            return Err("recording split unavailable");
        }
        self.request_part(edit.split, Some(edit.directory))
    }
    fn request_part(
        &self,
        request: Request,
        target: Option<std::path::PathBuf>,
    ) -> Result<u64, &'static str> {
        let guard = self.job.lock().unwrap();
        Self::check(guard.as_ref(), Some(request.run))?;
        let job = guard
            .as_ref()
            .filter(|j| j.tx.is_some() && !j.paused && !j.thread.is_finished())
            .ok_or("recording inactive")?;
        if let Some(dir) = &target {
            if self
                .retiring
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|old| !old.thread.is_finished())
                || job.directory() == *dir
            {
                return Err("recording directory unavailable");
            }
            let mut spec = job.spec.clone();
            spec.directory.clone_from(dir);
            spec.validate(spec.canvas.is_some())
                .map_err(|_| "recording directory unavailable")?;
        }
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
            (
                Phase::Waiting,
                if target.is_some() {
                    "recording_move_requested"
                } else {
                    "recording_split_requested"
                },
            )
        } else {
            return Err("recording split unavailable");
        };
        p.move_target = target;
        p.move_fault = None;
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

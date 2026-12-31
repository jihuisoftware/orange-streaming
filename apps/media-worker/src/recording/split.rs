//! Tag a future keyframe at admission. A slow disk must not allow a
//! keyframe that was already in the queue to satisfy a new request.
use super::{Job, Progress, Recorder};
use orange_program::recording::split::{
    Phase, Plan, RecoveryReport, Relocate, Request, Status, Trigger,
};
use std::time::Instant;

pub(super) struct Armed {
    pub(super) plan: Plan,
    at_ms: Option<u64>,
    pub(super) threshold: Option<u64>,
}

impl Armed {
    pub(super) fn new(
        plan: Plan,
        written: u64,
        reserve: u32,
        free: Option<u64>,
    ) -> Result<Self, &'static str> {
        if !plan.canonical.is_absolute()
            || plan.canonical.as_os_str().len() > 2048
            || !plan.trigger.valid()
        {
            return Err("recording directory unavailable");
        }
        let threshold = plan.trigger.threshold(reserve);
        if threshold.is_some() && free.is_none() {
            return Err("recording directory unavailable");
        }
        let at_ms = match plan.trigger {
            Trigger::After { seconds } => Some(
                written
                    .checked_add(u64::from(seconds) * 1000)
                    .ok_or("recording split limit")?,
            ),
            Trigger::LowSpace { .. } | Trigger::StorageFault => None,
        };
        Ok(Self {
            plan,
            at_ms,
            threshold,
        })
    }

    fn due(&self, p: &Progress) -> bool {
        (self.plan.trigger == Trigger::StorageFault && p.recovering())
            || self.at_ms.is_some_and(|at| p.duration_ms >= at)
            || self
                .threshold
                .zip(p.free_bytes)
                .is_some_and(|(limit, free)| free <= limit)
    }
}

pub(super) struct Recovery {
    started: Instant,
    pub(super) report: RecoveryReport,
}

impl Recovery {
    pub(super) fn new(run: u64, cause: super::Fault, from_part: u32) -> Self {
        Self {
            started: Instant::now(),
            report: RecoveryReport {
                run,
                cause,
                from_part,
                resumed_part: None,
                requested_idr: false,
                keyframe_ms: None,
                elapsed_ms: 0,
                discarded_video: 0,
                video_interval_ms: None,
                failure: None,
            },
        }
    }
    fn elapsed(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
    pub(super) fn snapshot(&self) -> RecoveryReport {
        let mut report = self.report;
        if report.failure.is_none() && report.resumed_part.is_none() {
            report.elapsed_ms = self.elapsed();
        }
        report
    }
    pub(super) fn finish(&mut self, result: Result<u32, super::Fault>) -> RecoveryReport {
        self.report.elapsed_ms = self.elapsed();
        match result {
            Ok(part) => self.report.resumed_part = Some(part),
            Err(code) => self.report.failure = Some(code),
        }
        self.report
    }
}

impl Recorder {
    // Only the feed that writes this recording may request its recovery IDR.
    // Source relays have no local video encoder and continue to pass through.
    pub(crate) fn take_backup_keyframe(&self, canvas: orange_program::canvas::Canvas) -> bool {
        let mut guard = self.job.lock().unwrap();
        let Some(job) = guard
            .as_mut()
            .filter(|j| j.spec.canvas == Some(canvas) && !j.paused && j.tx.is_some())
        else {
            return false;
        };
        if job.stop_if_due() {
            return false;
        }
        let mut p = job.shared.progress.lock().unwrap();
        if p.split.phase != Phase::Waiting || p.failure.is_some() || !p.recovering() {
            return false;
        }
        let r = &mut p.recovery.as_mut().unwrap().report;
        !std::mem::replace(&mut r.requested_idr, true)
    }
}

impl Progress {
    pub(super) fn recovering(&self) -> bool {
        self.recovery
            .as_ref()
            .is_some_and(|r| r.report.resumed_part.is_none())
    }

    pub(super) fn discard_video(&mut self) {
        if self.failure.is_none()
            && let Some(r) = &mut self.recovery
        {
            r.report.discarded_video = r.report.discarded_video.saturating_add(1);
        }
    }

    pub(super) fn planned_move(&self) -> Option<serde_json::Value> {
        let active = self.move_plan.as_ref().filter(|_| self.split.busy())?;
        Some(serde_json::json!({"trigger":active.plan.trigger,
            "remaining_ms":active.at_ms.map(|end|end.saturating_sub(self.duration_ms)),
            "threshold_bytes":active.threshold, "due":active.due(self)}))
    }

    // A keyframe can already be queued behind an earlier periodic boundary.
    // Only a tag from this still-pending plan can follow that rollover.
    pub(super) fn follows_rollover(&self, tag: u32) -> bool {
        self.move_plan.is_some() && self.split.phase == Phase::Queued && self.split.from_part == tag
    }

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
        if self.split.phase == Phase::Waiting
            && self.split.from_part == self.parts
            && self
                .move_plan
                .as_ref()
                .is_none_or(|armed| (self.has_audio || self.recovering()) && armed.due(self))
        {
            if self.recovering() {
                let r = self.recovery.as_mut().unwrap();
                r.report.keyframe_ms = Some(r.elapsed());
            }
            self.split.phase = Phase::Queued;
            return Some(self.parts);
        }
        None
    }
    pub(super) fn new_part(&mut self, sequence: u32, manual: bool) {
        if manual && self.failure.is_none() {
            self.split.phase = Phase::Sealing;
            self.split.from_part = sequence - 1;
        } else if matches!(self.split.phase, Phase::Waiting | Phase::Queued)
            && self.split.from_part < sequence
        {
            if self.move_plan.is_some() {
                if self.split.phase == Phase::Waiting {
                    self.split.from_part = sequence;
                }
            } else {
                // A manual split only applies to the reviewed segment.
                self.split.phase = Phase::Superseded;
            }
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
        self.request_part(request, None, None)
    }
    pub fn relocate(&self, edit: Relocate) -> Result<u64, &'static str> {
        if edit.split.cancel {
            return Err("recording split unavailable");
        }
        self.request_part(edit.split, Some(edit.directory), edit.plan)
    }
    fn request_part(
        &self,
        request: Request,
        target: Option<std::path::PathBuf>,
        plan: Option<Plan>,
    ) -> Result<u64, &'static str> {
        let guard = self.command_job(Some(request.run))?;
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
        let armed = plan
            .map(|v| Armed::new(v, p.duration_ms, job.spec.reserve_mib, p.free_bytes))
            .transpose()?;
        let (phase, event) = if request.cancel && p.split.phase == Phase::Waiting {
            (Phase::Cancelled, "recording_split_cancelled")
        } else if !request.cancel && p.split_status(true).ready {
            (
                Phase::Waiting,
                if let Some(armed) = &armed {
                    match armed.plan.trigger {
                        Trigger::After { .. } => "recording_move_timed",
                        Trigger::LowSpace { .. } => "recording_move_space",
                        Trigger::StorageFault => "recording_backup_armed",
                    }
                } else if target.is_some() {
                    "recording_move_requested"
                } else {
                    "recording_split_requested"
                },
            )
        } else {
            return Err("recording split unavailable");
        };
        p.move_target = target;
        p.move_plan = armed;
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

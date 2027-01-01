//! The encoder never waits for file I/O. A slow recorder is closed rather
//! than dropping individual dependent frames or blocking the RTMP senders.
mod deferred;
pub(crate) use deferred::Permit;
mod marks;
mod replay;
mod retention;
mod split;
mod start;
#[cfg(test)]
mod tests;
mod timer;
mod window;
mod writer;

use crate::encode::RecordingTail;
use crate::rtmp::{Headers, Message};
use orange_program::{
    canvas::Canvas,
    recording::{Fault, MIB, Recording, Run},
};
use orange_sessions::Reporter;
use serde_json::{Value, json};
use std::time::Instant;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, SyncSender},
    },
    thread::{self, JoinHandle},
};

const MAX_PACKETS: usize = 192;

const MAX_BYTES: usize = 16 * 1024 * 1024;

enum Item {
    Media(
        Message,
        Option<Box<Headers>>,
        Option<u32>,
        Option<(u64, usize)>,
    ),
    AudioTail(RecordingTail),
    Pause,
    Boundary,
}
impl Item {
    fn size(&self) -> usize {
        match self {
            Self::AudioTail(tail) => tail.size(),
            Self::Media(Message::Video(_, p) | Message::Audio(_, p), headers, _, _) => {
                p.len()
                    + headers.as_ref().map_or(0, |h| {
                        h.video.as_ref().map_or(0, |v| v.len())
                            + h.audio.as_ref().map_or(0, |a| a.len())
                    })
            }
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Issue {
    code: Fault,
    text: &'static str,
}
impl From<Fault> for Issue {
    fn from(code: Fault) -> Self {
        Self {
            code,
            text: code.label(),
        }
    }
}
impl From<&'static str> for Issue {
    fn from(text: &'static str) -> Self {
        Self {
            code: Fault::Container,
            text,
        }
    }
}
impl Issue {
    fn io(err: std::io::Error, fallback: Fault) -> Self {
        if err.kind() == std::io::ErrorKind::StorageFull
            || (cfg!(windows) && matches!(err.raw_os_error(), Some(39 | 112)))
        {
            Fault::DiskFull.into()
        } else {
            fallback.into()
        }
    }
}
#[derive(Default)]
struct Progress {
    retention: retention::State,
    split: orange_program::recording::split::Status,
    move_target: Option<std::path::PathBuf>,
    move_fault: Option<Fault>,
    move_plan: Option<split::Armed>,
    recovery: Option<split::Recovery>,
    draining_directory: Option<std::path::PathBuf>,
    has_audio: bool,
    // A pause stops admission immediately, but only the writer can
    // acknowledge that all earlier data and both parts have been sealed.
    pending_pauses: usize,
    pending_boundaries: usize,
    latest_video_ms: Option<u64>,
    last_written_dts: Option<u32>,
    latest_video_at: Option<Instant>,
    in_flight: Option<Instant>,
    max_write_ms: u64,
    expired: u32,
    retention_failed: bool,
    parts: u32,
    bytes: u64,
    duration_ms: u64,
    path: Option<std::path::PathBuf>,
    free_bytes: Option<u64>,
    writing: bool,
    failure: Option<Issue>,
}
impl Progress {
    fn mark_position(&self) -> Option<u64> {
        self.latest_video_at
            .filter(|at| at.elapsed() < std::time::Duration::from_secs(3))
            .and(self.latest_video_ms)
    }
}
#[derive(Default)]
struct Shared {
    approved_directory: Option<std::path::PathBuf>,
    run: Option<(u64, Recording)>,
    queued_packets: AtomicUsize,
    peak_packets: AtomicUsize,
    #[cfg(test)]
    injection: tests::Injection,
    peak_queued: AtomicUsize,
    progress: Mutex<Progress>,
    queued_bytes: AtomicUsize,
    history: Option<Reporter>,
}
struct WriteGuard<'a>(&'a Shared);
impl Drop for WriteGuard<'_> {
    fn drop(&mut self) {
        let mut p = self.0.progress.lock().unwrap();
        if let Some(at) = p.in_flight.take() {
            p.max_write_ms = p.max_write_ms.max(at.elapsed().as_millis() as u64);
        }
    }
}
impl Shared {
    fn begin_write(&self) -> WriteGuard<'_> {
        self.progress.lock().unwrap().in_flight = Some(Instant::now());
        WriteGuard(self)
    }
    fn report(&self, closed: bool) {
        if let (Some(reporter), Some((number, spec))) = (&self.history, &self.run) {
            let p = self.progress.lock().unwrap();
            reporter.recording_run(Run {
                clean: spec.clean,
                number: *number,
                container: spec.container,
                canvas: spec.canvas,
                reserve_mib: spec.reserve_mib,
                last_free_mib: p.free_bytes.map(|n| n / MIB),
                parts: p.parts,
                bytes: p.bytes,
                duration_ms: p.duration_ms,
                peak_queued_bytes: self.peak_queued.load(Ordering::Relaxed),
                peak_queued_packets: self.peak_packets.load(Ordering::Relaxed),
                max_write_ms: p
                    .max_write_ms
                    .max(p.in_flight.map_or(0, |t| t.elapsed().as_millis() as u64)),
                fault: p.failure.map(|e| e.code),
                closed,
                retention_failed: p.retention_failed,
            });
        }
    }
    fn event(&self, state: &str) {
        if let Some(reporter) = &self.history {
            reporter.observe(&json!({"recording_event":state}));
        }
    }
    fn report_recovery(&self, receipt: orange_program::recording::split::RecoveryReport) {
        if let Some(history) = &self.history {
            history.observe(&json!({"recording_recovery_event":receipt}));
        }
    }
    fn fail(&self, reason: Issue) {
        let mut p = self.progress.lock().unwrap();
        if p.failure.is_none() {
            p.failure = Some(reason);
            if p.split.busy() {
                p.split.phase = orange_program::recording::split::Phase::Failed;
            }
            p.writing = false;
            let failed = p
                .recovery
                .as_mut()
                .filter(|r| r.report.resumed_part.is_none())
                .map(|r| r.finish(Err(reason.code)));
            drop(p);
            if let Some(receipt) = failed {
                self.report_recovery(receipt);
                self.event("recording_backup_failed");
            }
            self.event("recording_failed");
            self.report(false);
        }
    }
}

struct Job {
    window_closed: Option<orange_program::end_timer::start::Close>,
    cutoff: Option<window::Cutoff>,
    stop_timer: crate::end_timer::State,
    timer_elapsed: bool,
    monitor_epoch: u64,
    replay: replay::Buffer,
    tail: RecordingTail,
    spec: Recording,
    tx: Option<SyncSender<Item>>,
    shared: Arc<Shared>,
    thread: JoinHandle<()>,
    paused: bool,
}
impl Job {
    fn uses_directory(&self, dir: &std::path::Path) -> bool {
        let p = self.shared.progress.lock().unwrap();
        p.path
            .as_ref()
            .and_then(|path| path.parent())
            .unwrap_or(&self.spec.directory)
            == dir
            || p.draining_directory.as_deref() == Some(dir)
            || (p.move_target.as_deref() == Some(dir)
                && matches!(
                    p.split.phase,
                    orange_program::recording::split::Phase::Queued
                        | orange_program::recording::split::Phase::Failed
                ))
    }
    fn directory(&self) -> std::path::PathBuf {
        self.shared
            .progress
            .lock()
            .unwrap()
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .unwrap_or(&self.spec.directory)
            .to_owned()
    }

    fn boundary(&mut self) {
        self.cancel_wait();
        self.monitor_epoch = self.monitor_epoch.saturating_add(1);
        self.replay.reset();
        self.shared.progress.lock().unwrap().pending_boundaries += 1;
        self.enqueue(Item::Boundary);
    }
    fn finish_audio(&mut self) {
        let tail = std::mem::take(&mut self.tail);
        if self.tx.is_some() && tail.pending() {
            self.enqueue(Item::AudioTail(tail));
        }
    }
    fn enqueue(&mut self, item: Item) {
        if self.thread.is_finished() || self.shared.progress.lock().unwrap().failure.is_some() {
            self.tx = None;
            return;
        }
        let Some(tx) = self.tx.as_ref() else { return };
        let bytes = item.size();
        let total = self.shared.queued_bytes.fetch_add(bytes, Ordering::Relaxed) + bytes;
        let packets = self.shared.queued_packets.fetch_add(1, Ordering::Relaxed) + 1;
        let fault = if total > MAX_BYTES {
            Some(Fault::QueueBytes)
        } else if packets > MAX_PACKETS {
            Some(Fault::QueuePackets)
        } else {
            match tx.try_send(item) {
                Ok(()) => None,
                Err(mpsc::TrySendError::Full(_)) => Some(Fault::QueuePackets),
                Err(mpsc::TrySendError::Disconnected(_)) => Some(Fault::Writer),
            }
        };
        if let Some(code) = fault {
            self.shared.queued_bytes.fetch_sub(bytes, Ordering::Relaxed);
            self.shared.queued_packets.fetch_sub(1, Ordering::Relaxed);
            self.shared.fail(code.into());
            self.tx = None;
        } else {
            self.shared.peak_queued.fetch_max(total, Ordering::Relaxed);
            self.shared
                .peak_packets
                .fetch_max(packets, Ordering::Relaxed);
        }
    }

    fn status(&self) -> Value {
        let mut p = self.shared.progress.lock().unwrap();
        let state = if p.failure.is_some() {
            "failed"
        } else if self.thread.is_finished() {
            "stopped"
        } else if self.tx.is_none() {
            "finishing"
        } else if self.paused && p.pending_pauses > 0 {
            "pausing"
        } else if self.paused {
            "paused"
        } else if p.writing && p.pending_pauses == 0 && p.pending_boundaries == 0 {
            "recording"
        } else {
            "waiting_keyframe"
        };
        let busy_ms = p.in_flight.map_or(0, |t| t.elapsed().as_millis() as u64);
        let finished = self.thread.is_finished();
        let queued = if finished {
            0
        } else {
            self.shared.queued_bytes.load(Ordering::Relaxed)
        };
        let remaining = p.free_bytes.and_then(|free| {
            if p.duration_ms < 3000 || p.bytes == 0 {
                return None;
            }
            let available = free
                .saturating_sub(self.spec.reserve_bytes())
                .saturating_sub(queued as u64);
            Some(
                (u128::from(available) * u128::from(p.duration_ms) / (1000 * u128::from(p.bytes)))
                    .min(u128::from(u64::MAX)) as u64,
            )
        });
        let protection = self.spec.keep_recent.map(|_| {
            p.retention
                .status(!finished && self.tx.is_some() && state != "failed")
        });
        json!({"state":state,"protection":protection, "canvas":self.spec.canvas, "clean":self.spec.clean, "parts":p.parts,
             "monitor_epoch":(state=="recording").then_some(self.monitor_epoch),
             "split":p.split_status(state=="recording"),
             "relocation":{"version":1,"plans":true,"storage_fault":true,"recovery":p.recovery.as_ref().map(split::Recovery::snapshot),"plan":p.planned_move(),"requested":p.move_target.is_some(),"segment_seconds":self.spec.segment_seconds,"fault":p.move_fault},
             "segment_video_ms":if state=="recording"{p.mark_position()}else{None},
             "run":self.shared.run.as_ref().map(|r|r.0),"reserve_mib":self.spec.reserve_mib,
             "remaining_seconds":remaining,"can_restart":finished,"write_busy_ms":busy_ms,"max_write_ms":p.max_write_ms.max(busy_ms),
             "queued_packets":if finished{0}else{self.shared.queued_packets.load(Ordering::Relaxed)},
             "peak_queued_packets":self.shared.peak_packets.load(Ordering::Relaxed),"packet_limit":MAX_PACKETS,"byte_limit":MAX_BYTES,
             "container":self.spec.container,
             "keep_recent":self.spec.keep_recent,"expired":p.expired,"retention_failed":p.retention_failed,
             "path":p.path, "bytes":p.bytes, "duration_ms":p.duration_ms,
             "free_bytes":p.free_bytes,
             "peak_queued_bytes":self.shared.peak_queued.load(Ordering::Relaxed),
             "queued_bytes":queued,"fault":p.failure.map(|e|e.code),
             "error":p.failure.map(|e|e.text)})
    }
}

#[derive(Default)]
pub struct Recorder {
    scheduled_start: Mutex<start::State>,
    start_changed: tokio::sync::Notify,
    timer_changed: tokio::sync::Notify,
    clean_failed: AtomicBool,
    next: AtomicUsize,
    marks: Mutex<marks::State>,
    saves: Mutex<replay::Saves>,
    #[cfg(test)]
    inject: Mutex<tests::Injection>,
    // At most one failed writer may finish in the background while its
    // replacement records to a different directory. No unbounded retries.
    retiring: Mutex<Option<Job>>,
    job: Mutex<Option<Job>>,
    history: Option<Reporter>,
}
impl Recorder {
    pub fn new(history: Option<Reporter>) -> Self {
        Self {
            history,
            ..Self::default()
        }
    }
    fn check(job: Option<&Job>, expected: Option<u64>) -> Result<(), &'static str> {
        let current = job
            .and_then(|j| j.shared.run.as_ref().map(|r| r.0))
            .unwrap_or(0);
        if expected.is_some_and(|n| n != current) {
            return Err("recording changed");
        }
        Ok(())
    }
    // A control command can acquire the same lock as the timer task just
    // after expiry. Settle the deadline before inspecting or mutating this
    // run, even if it is paused or has no incoming packets.
    fn command_job(
        &self,
        expected: Option<u64>,
    ) -> Result<std::sync::MutexGuard<'_, Option<Job>>, &'static str> {
        let mut guard = self.job.lock().unwrap();
        Self::check(guard.as_ref(), expected)?;
        if let Some(job) = guard.as_mut() {
            job.stop_if_due();
        }
        Ok(guard)
    }

    pub fn start(&self, spec: Recording) -> Result<(), &'static str> {
        self.start_if(spec, None)
    }
    pub fn start_if(&self, spec: Recording, expected: Option<u64>) -> Result<(), &'static str> {
        let mut schedule = self.scheduled_start.lock().unwrap();
        if schedule.armed() {
            return Err("recording start changed");
        }
        self.start_inner(spec, expected, None, None)?;
        schedule.declined = false;
        schedule.skipped = None;
        Ok(())
    }

    fn start_inner(
        &self,
        spec: Recording,
        expected: Option<u64>,
        approved_directory: Option<std::path::PathBuf>,
        cutoff: Option<window::Cutoff>,
    ) -> Result<(), &'static str> {
        let mut job = self.job.lock().unwrap();
        Self::check(job.as_ref(), expected)?;
        if self.clean_failed.load(Ordering::Acquire) {
            return Err("clean encoder failed");
        }
        let mut retiring = self.retiring.lock().unwrap();
        if retiring.as_ref().is_some_and(|j| j.thread.is_finished()) {
            *retiring = None;
        }
        if retiring
            .as_ref()
            .is_some_and(|j| j.uses_directory(&spec.directory))
        {
            return Err("recording busy");
        }
        let redirect = job.as_ref().is_some_and(|j| !j.thread.is_finished());
        if let Some(current) = job.as_ref()
            && redirect
            && (retiring.is_some()
                || current.uses_directory(&spec.directory)
                || current.shared.progress.lock().unwrap().failure.is_none())
        {
            return Err("recording busy");
        }
        let (tx, rx) = mpsc::sync_channel(MAX_PACKETS);
        let number = self.next.fetch_add(1, Ordering::Relaxed) as u64 + 1;
        let shared = Arc::new(Shared {
            approved_directory,
            run: Some((number, spec.clone())),
            #[cfg(test)]
            injection: std::mem::take(&mut *self.inject.lock().unwrap()),
            history: self.history.clone(),
            ..Default::default()
        });
        let writer = shared.clone();
        let settings = spec.clone();
        let thread = thread::Builder::new()
            .name("local-recording".into())
            .spawn(move || {
                writer.report(false);
                let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if let Some(folder) = &writer.approved_directory {
                        start::check_folder(&settings, folder)?;
                    }
                    writer::run(&settings, &writer, &rx)
                }));
                match run {
                    Ok(Err(reason)) => writer.fail(reason),
                    Err(_) => writer.fail(Fault::Writer.into()),
                    Ok(Ok(())) => {
                        if writer.progress.lock().unwrap().failure.is_none() {
                            writer.event("recording_stopped");
                        }
                    }
                }
                writer.report(true);
            })
            .map_err(|_| "recording thread unavailable")?;
        if redirect && let Some(mut previous) = job.take() {
            previous.replay.disable();
            previous.tx = None;
            *retiring = Some(previous);
        }
        *job = Some(Job {
            window_closed: None,
            cutoff,
            stop_timer: Default::default(),
            timer_elapsed: false,
            monitor_epoch: 1,
            replay: Default::default(),
            tail: Default::default(),
            spec,
            tx: Some(tx),
            shared,
            thread,
            paused: false,
        });
        Ok(())
    }

    pub fn send(&self, canvas: Option<Canvas>, headers: &Headers, msg: &Message) {
        self.send_frame(canvas, headers, msg, None);
    }
    pub fn send_frame(
        &self,
        canvas: Option<Canvas>,
        headers: &Headers,
        msg: &Message,
        pcm: Option<(u64, &[i16])>,
    ) {
        let mut guard = self.job.lock().unwrap();
        if let Some(job) = guard.as_mut()
            && job.tx.is_some()
            && !job.paused
            && job.spec.canvas == canvas
        {
            if job.stop_if_due() {
                return;
            }
            Self::push(job, headers, msg, pcm);
        }
    }
    fn push(job: &mut Job, headers: &Headers, msg: &Message, pcm: Option<(u64, &[i16])>) {
        let key = match msg {
            Message::Video(_, data) if data.get(1) == Some(&1) => data[0] == 0x17,
            Message::Audio(_, data) if data.get(1) == Some(&1) => false,
            _ => return,
        };
        let (split, recovery) = {
            let mut progress = job.shared.progress.lock().unwrap();
            let waiting = progress.recovering()
                && progress.split.phase == orange_program::recording::split::Phase::Waiting;
            let tag = if key && headers.audio.is_some() && headers.video.is_some() {
                progress.claim_split()
            } else {
                None
            };
            if waiting && tag.is_none() && matches!(msg, Message::Video(..)) {
                progress.discard_video();
            }
            (tag, waiting)
        };
        if recovery {
            // No pre-fault tail or pending replay may cross a disk gap.
            job.replay.disable();
            job.tail = Default::default();
            if split.is_none() {
                return;
            }
            job.monitor_epoch = job.monitor_epoch.saturating_add(1);
        }
        // The stop/pause lock also admits the matching recording mix.
        // A cut cannot include a later frame even while RTMP continues.
        match (msg, pcm) {
            (Message::Video(ts, _), Some((at, data))) => {
                if (ts.wrapping_sub((at / 48) as u32) as i32).unsigned_abs() <= 1 {
                    job.tail.picture(at, data);
                } else {
                    job.tail = Default::default();
                }
            }
            (Message::Audio(ts, _), _) => job.tail.audio(*ts),
            _ => {}
        }
        let snapshot = key.then(|| {
            Box::new(Headers {
                metadata: None,
                video: headers.video.clone(),
                audio: headers.audio.clone(),
            })
        });

        // Preserve the programme sample alongside the accepted picture.
        // External publishers have no native programme clock.
        let stamp = pcm.map(|(at, data)| (at, data.len()));
        job.enqueue(Item::Media(msg.clone(), snapshot, split, stamp));
        if job.tx.is_some() {
            job.replay.push_frame(headers, msg, key, &job.tail);
        } else {
            job.replay.disable();
        }
    }
    pub fn encoder_gap(&self, canvas: Option<Canvas>) {
        if let Some(job) = self.job.lock().unwrap().as_mut()
            && job.spec.canvas == canvas
            && !job.paused
        {
            job.tail = Default::default();
            job.boundary();
        }
    }
    pub fn disconnected(&self) {
        if let Some(job) = self.job.lock().unwrap().as_mut() {
            job.boundary();
        }
    }
    #[cfg(test)]
    pub fn pause(&self, paused: bool) -> Result<(), &'static str> {
        self.pause_if(paused, None)
    }
    pub fn pause_if(&self, paused: bool, expected: Option<u64>) -> Result<(), &'static str> {
        let mut guard = self.command_job(expected)?;
        let job = guard
            .as_mut()
            .filter(|j| {
                j.tx.is_some()
                    && !j.thread.is_finished()
                    && j.shared.progress.lock().unwrap().failure.is_none()
            })
            .ok_or("recording inactive")?;
        if paused != job.paused {
            job.monitor_epoch = job.monitor_epoch.saturating_add(1);
            job.paused = paused;
            if paused {
                job.cancel_wait();
                job.replay.reset();
                job.shared.progress.lock().unwrap().pending_pauses += 1;
                job.finish_audio();
                job.enqueue(Item::Pause);
            }
            job.shared.event(if paused {
                "recording_paused"
            } else {
                "recording_resumed"
            });
        }
        Ok(())
    }
    pub fn silence_pending(&self) {
        if let Some(job) = self.job.lock().unwrap().as_mut() {
            job.tail.silence_pending();
        }
    }
    pub fn armed_run(&self) -> Option<u64> {
        let guard = self.job.lock().unwrap();
        let job = guard.as_ref()?;
        if job.tx.is_none()
            || job.thread.is_finished()
            || job.shared.progress.lock().unwrap().failure.is_some()
        {
            return None;
        }
        job.shared.run.as_ref().map(|r| r.0)
    }
    #[cfg(test)]
    pub fn armed(&self) -> bool {
        self.armed_run().is_some()
    }
    pub fn video_failed(&self) {
        let mut guard = self.job.lock().unwrap();
        self.clean_failed.store(true, Ordering::Release);
        if let Some(job) = guard.as_mut()
            && job.spec.clean
            && job.tx.is_some()
            && !job.stop_if_due()
        {
            job.shared.fail(Fault::Video.into());
            job.replay.disable();
            job.tx = None;
        }
    }
    // Private AAC work runs outside the recorder lock. Its result belongs
    // only to the run that requested it, even across a rapid stop/restart.
    pub fn audio_failed(&self, run: u64) {
        if let Ok(mut guard) = self.command_job(Some(run))
            && let Some(job) = guard.as_mut()
            && job.tx.is_some()
        {
            job.shared.fail(Fault::Audio.into());
            job.replay.disable();
            job.tx = None;
        }
    }
    /// A pause, encoder gap, stop or writer replacement retires the
    /// previous monitor permission even if the canvas did not change.
    pub fn monitor_tap(&self, canvas: Canvas) -> Option<orange_program::monitor_feed::Tap> {
        let guard = self.job.lock().unwrap();
        let job = guard.as_ref()?;
        if job.paused
            || job.spec.canvas != Some(canvas)
            || job.tx.is_none()
            || job.thread.is_finished()
        {
            return None;
        }
        let p = job.shared.progress.lock().unwrap();
        let run = job.shared.run.as_ref()?.0;
        (p.writing && p.pending_pauses == 0 && p.pending_boundaries == 0 && p.failure.is_none())
            .then_some(orange_program::monitor_feed::Tap::Recording {
                run,
                epoch: job.monitor_epoch,
            })
    }
    pub fn writing(&self) -> bool {
        self.writing_epoch().is_some()
    }
    /// A pause or restart breaks the interval observed by the audio desk.
    pub(crate) fn writing_epoch(&self) -> Option<(u64, u64)> {
        let guard = self.job.lock().unwrap();
        let job = guard.as_ref()?;
        let p = job.shared.progress.lock().unwrap();
        (job.tx.is_some() && !job.paused && p.writing && p.failure.is_none()).then(|| {
            (
                job.shared.run.as_ref().map_or(0, |r| r.0),
                job.monitor_epoch,
            )
        })
    }
    pub fn status(&self) -> Value {
        self.control_status(false)
    }
    pub fn control_status(&self, timer: bool) -> Value {
        let mut guard = self.job.lock().unwrap();
        let Some(active) = guard.as_mut() else {
            return Value::Null;
        };
        let mut status = active.status();
        if timer {
            if let Some(reason) = active.window_closed {
                status["window_closed"] = json!(reason);
            }
            if active.timer_elapsed {
                status["timer_elapsed"] = true.into();
            } else if active.tx.is_some()
                && status["state"] != "failed"
                && !active.thread.is_finished()
            {
                if let Some(limit) = &active.cutoff {
                    status["window_stop"] =
                        json!({"end":limit.window.end,"remaining_ms":limit.remaining_ms()});
                } else {
                    status["stop_timer"] = json!(active.stop_timer.snapshot(Instant::now()));
                }
            }
        }
        let failed = self.clean_failed.load(Ordering::Acquire);
        if active.tx.is_none()
            || status["state"] == "failed"
            || active.thread.is_finished()
            || (status["relocation"]["recovery"].is_object()
                && status["relocation"]["recovery"]["resumed_part"].is_null())
        {
            active.replay.disable();
        } else {
            active.replay.expire();
        }
        if let Some(history) = &self.history {
            status["bookmarks"] = self.marks.lock().unwrap().snapshot(history.status().0);
            status["replay"] = self
                .saves
                .lock()
                .unwrap()
                .snapshot(&active.replay, history.elapsed_ms());
        }
        let retiring = self.retiring.lock().unwrap();
        let older = retiring.as_ref().filter(|j| !j.thread.is_finished());
        if let Some(old) = older {
            status["draining_run"] = json!(old.shared.run.as_ref().map(|r| r.0));
            status["busy_directory"] = json!(old.directory());
        } else if status["state"] == "failed" && status["can_restart"] == false {
            status["can_redirect"] = true.into();
            status["busy_directory"] = json!(active.directory());
        }
        if failed {
            status["can_restart"] = false.into();
            status["can_redirect"] = false.into();
            status["clean_encoder_failed"] = true.into();
        }
        status
    }
    // The programme has already drained its own encoders on a clean
    // shutdown. Never synthesize an extra tail for an encoder failure.
    pub fn stop(&self) {
        self.end_start();
        if let Some(job) = self.job.lock().unwrap().as_mut() {
            job.close_window(orange_program::end_timer::start::Close::SessionEnd);
            job.cancel_wait();
            job.tail = Default::default();
            job.replay.disable();
            job.tx = None;
        }
    }
    pub fn stop_if(&self, expected: Option<u64>) -> Result<(), &'static str> {
        let schedule = self.scheduled_start.lock().unwrap();
        if schedule.armed() {
            return Err("recording start changed");
        }
        let mut job = self.command_job(expected)?;
        if let Some(job) = job.as_mut()
            && job.tx.is_some()
        {
            job.close_window(orange_program::end_timer::start::Close::Operator);
            job.stop_recording();
        }
        Ok(())
    }
    pub fn finish(&self) -> bool {
        self.end_start();
        let mut complete = true;
        let job = self.job.lock().unwrap().take();
        let retiring = self.retiring.lock().unwrap().take();
        for mut job in [job, retiring].into_iter().flatten() {
            job.close_window(orange_program::end_timer::start::Close::SessionEnd);
            job.cancel_wait();
            job.tx = None;
            if job.thread.join().is_err() || job.shared.progress.lock().unwrap().failure.is_some() {
                complete = false;
            }
        }
        // Drain requested exports before the parent closes the local journal.
        // A failed export never turns a successful recording into a failure.
        self.saves.lock().unwrap().finish();
        complete
    }
}

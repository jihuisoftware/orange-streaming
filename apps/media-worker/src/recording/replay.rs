//! Opt-in, bounded replay of the recording mix. Keep a complete, decodable
//! suffix across normal file splits. Never touch the filesystem on admission.
mod postroll;
#[cfg(test)]
mod tests;
mod writer;
use super::{Headers, Message, Recorder, Recording, RecordingTail, Reporter, Value, json};
use bytes::Bytes;
use orange_sessions::clips::{Clip, LIMIT, Operation, Request, WINDOWS};
use std::{
    collections::VecDeque,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_PACKETS: usize = 8192;
const GAP: u32 = 3000;
const STALE: &str = "replay changed";
const WAIT: &str = "replay not ready";
const BUSY: &str = "replay busy";

#[derive(Clone)]
struct Packet {
    ts: u32,
    data: Bytes,
    key: bool,
}

#[derive(Default, Clone)]
struct Window {
    video: VecDeque<Packet>,
    audio: VecDeque<Packet>,
    avc: Bytes,
    aac: Bytes,
    bytes: usize,
    recent: Option<Instant>,
}

impl Window {
    fn span(&self) -> u32 {
        self.video
            .front()
            .zip(self.video.back())
            .map_or(0, |(a, b)| b.ts.wrapping_sub(a.ts))
    }
    fn len(&self) -> usize {
        self.video.len() + self.audio.len()
    }
    fn ready(&self) -> bool {
        let (Some(start), Some(end), Some(first), Some(last)) = (
            self.video.front(),
            self.video.back(),
            self.audio.front(),
            self.audio.back(),
        ) else {
            return false;
        };
        start.key
            && self.span() >= 500
            && first.ts.wrapping_sub(start.ts) <= 500
            && (last.ts.wrapping_sub(end.ts) as i32).unsigned_abs() <= 500
            && self
                .recent
                .is_some_and(|t| t.elapsed() < Duration::from_millis(GAP.into()))
    }
    fn trim(&mut self, ms: u32) {
        while self.video.front().is_some_and(|p| {
            !p.key || self.span() >= ms || self.bytes > MAX_BYTES || self.len() > MAX_PACKETS
        }) {
            self.bytes -= self.video.pop_front().unwrap().data.len();
            if let Some(next) = self.video.front() {
                while self
                    .audio
                    .front()
                    .is_some_and(|a| (a.ts.wrapping_sub(next.ts) as i32) < 0)
                {
                    self.bytes -= self.audio.pop_front().unwrap().data.len();
                }
            }
        }
        if self.video.is_empty() {
            *self = Self::default();
        }
    }
}

#[derive(Default)]
pub(super) struct Buffer {
    seconds: u32,
    revision: u64,
    window: Window,
    postroll: Option<postroll::Plan>,
    notice: Option<&'static str>,
}
impl Buffer {
    pub(super) fn disable(&mut self) {
        if self.seconds != 0 {
            self.reset();
            self.seconds = 0;
        }
    }
    pub(super) fn reset(&mut self) {
        if self.seconds != 0 {
            self.abandon(postroll::INTERRUPTED);
            self.revision += 1;
            self.window = Window::default();
        }
    }
    pub(super) fn expire(&mut self) {
        if self
            .window
            .recent
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(u64::from(GAP)))
        {
            self.reset();
        }
    }
    fn enable(&mut self, seconds: u32) -> Result<(), &'static str> {
        if !WINDOWS.contains(&seconds) || self.seconds != 0 {
            return Err(STALE);
        }
        self.seconds = seconds;
        self.reset();
        Ok(())
    }
    #[cfg(test)]
    fn push(&mut self, h: &Headers, msg: &Message, key: bool) {
        self.push_frame(h, msg, key, &RecordingTail::default());
    }
    pub(super) fn push_frame(
        &mut self,
        h: &Headers,
        msg: &Message,
        key: bool,
        tail: &RecordingTail,
    ) {
        if self.seconds == 0 {
            return;
        }
        let (ts, data, video) = match msg {
            Message::Video(ts, bytes) => (*ts, bytes, true),
            Message::Audio(ts, bytes) => (*ts, bytes, false),
            _ => return,
        };
        let (Some(avc), Some(aac)) = (&h.video, &h.audio) else {
            if !self.window.video.is_empty() {
                self.reset();
            }
            return;
        };
        if avc.len() > 65536 || aac.len() > 66 || data.len() > 2 * 1024 * 1024 {
            self.reset();
            return;
        }
        let w = &self.window;
        if let Some(start) = w.video.front() {
            // AAC from just before an IDR may be delivered after it.
            if !video && (ts.wrapping_sub(start.ts) as i32) < 0 {
                return;
            }
            let (own, other) = if video {
                (&w.video, &w.audio)
            } else {
                (&w.audio, &w.video)
            };
            if avc != &w.avc
                || aac != &w.aac
                || own
                    .back()
                    .is_some_and(|p| !(1..=GAP).contains(&ts.wrapping_sub(p.ts)))
                || other
                    .back()
                    .is_some_and(|p| (ts.wrapping_sub(p.ts) as i32).unsigned_abs() > GAP)
                || w.recent
                    .is_some_and(|at| at.elapsed() > Duration::from_millis(GAP.into()))
            {
                self.reset();
            }
        }
        let w = &mut self.window;
        if w.video.is_empty() {
            if !key || !video {
                return;
            }
            w.avc = avc.clone();
            w.aac = aac.clone();
        }
        let packet = Packet {
            ts,
            data: data.clone(),
            key,
        };
        let extra = self.postroll.as_ref().map(|_| packet.clone());
        w.bytes += data.len();
        if video {
            w.video.push_back(packet);
            w.recent = Some(Instant::now());
        } else {
            w.audio.push_back(packet);
        }
        w.trim(self.seconds * 1000);
        if w.video.is_empty() {
            // No decodable suffix survived the cap. Invalidate queued saves
            // for this window even if a new IDR arrives before the next poll.
            self.abandon(postroll::INTERRUPTED);
            self.revision += 1;
        } else if let Some(packet) = extra {
            self.extend_cut(packet, video, tail);
        }
    }
}

struct Cut {
    window: Window,
    tail: RecordingTail,
    spec: Recording,
    run: u64,
    number: u32,
    seconds: u32,
}

struct Saved {
    clip: Clip,
    registered: bool,
}

type Outcome = Result<Saved, &'static str>;

#[derive(Default)]
pub(super) struct Saves {
    count: u32,
    pending: Option<JoinHandle<Option<Outcome>>>,
    last: Option<Outcome>,
}
impl Saves {
    pub(super) fn finish(&mut self) {
        if let Some(handle) = self.pending.take() {
            match handle.join() {
                Ok(Some(result)) => self.last = Some(result),
                Ok(None) => self.count -= 1, // The reserved number never reached the file writer.
                Err(_) => self.last = Some(Err("回放写入异常，请核对录像目录")),
            }
        }
    }
    fn poll(&mut self) {
        if self.pending.as_ref().is_some_and(JoinHandle::is_finished) {
            self.finish();
        }
    }
    pub(super) fn snapshot(&mut self, buffer: &Buffer, seen: u64) -> Value {
        self.poll();
        let w = &buffer.window;
        let last = self.last.as_ref().map(|result| match result {
            Ok(saved) => json!({"clip":&saved.clip,"registered":saved.registered}),
            Err(reason) => json!({"error":reason}),
        });
        json!({"revision":buffer.revision,"seen_ms":seen,"seconds":buffer.seconds,"available_ms":w.span(),
            "bytes":w.bytes,"limit":MAX_BYTES,"ready":w.ready() && self.count<LIMIT && self.pending.is_none(),
            "saving":self.pending.is_some(),"count":self.count.saturating_sub(u32::from(buffer.postroll.is_some())),"last":last,
            "postroll_version":1,"collecting":buffer.postroll.as_ref().map(postroll::Plan::status),"notice":buffer.notice})
    }
}

impl Recorder {
    pub fn replay(&self, request: Request) -> Result<u64, &'static str> {
        let history = self
            .history
            .as_ref()
            .ok_or("recording history unavailable")?;
        let mut guard = self.job.lock().unwrap();
        Self::check(guard.as_ref(), Some(request.run))?;
        let job = guard
            .as_mut()
            .filter(|j| j.tx.is_some() && !j.thread.is_finished())
            .ok_or("recording inactive")?;
        if request.revision != job.replay.revision
            || history
                .elapsed_ms()
                .checked_sub(request.seen_ms)
                .is_none_or(|delay| delay > u64::from(GAP))
        {
            return Err(STALE);
        }
        if request.operation == Operation::CancelAfter {
            if !job.replay.abandon(postroll::CANCELLED) {
                return Err(STALE);
            }
            job.replay.revision += 1;
            return Ok(job.replay.revision);
        }
        if request.operation == Operation::Disable {
            job.replay.disable();
            return Ok(job.replay.revision);
        }
        {
            let p = job.shared.progress.lock().unwrap();
            if job.paused
                || !p.writing
                || p.failure.is_some()
                || p.pending_boundaries > 0
                || p.pending_pauses > 0
                || p.mark_position().is_none()
            {
                return Err("recording inactive");
            }
        }
        if let Operation::Enable { seconds } = request.operation {
            job.replay.enable(seconds)?;
            job.replay.notice = None;
            return Ok(job.replay.revision);
        }
        let mut saves = self.saves.lock().unwrap();
        saves.poll();
        if saves.pending.is_some() {
            return Err(BUSY);
        }
        if saves.count >= LIMIT || !job.replay.window.ready() {
            return Err(WAIT);
        }
        let cut = Cut {
            window: job.replay.window.clone(),
            tail: job.tail.clone(),
            spec: orange_program::recording::Recording {
                directory: job.directory(),
                ..job.spec.clone()
            },
            run: request.run,
            number: saves.count + 1,
            seconds: job.replay.seconds,
        };
        let prepared = match request.operation {
            Operation::Save => postroll::Export::Now(Box::new(cut)),
            Operation::SaveAfter { seconds } => {
                let (plan, receiver) = postroll::Plan::new(cut, seconds)?;
                job.replay.postroll = Some(plan);
                postroll::Export::After(receiver)
            }
            _ => return Err(STALE),
        };
        job.replay.notice = None;
        job.replay.revision += 1;
        let revision = job.replay.revision;
        // Only the command thread starts a writer. A future cut signals
        // this same writer through a bounded channel on the final packet.
        drop(guard);
        let history = history.clone();
        let handle = thread::Builder::new()
            .name("instant-replay".into())
            .spawn(move || prepared.receive().map(|cut| writer::write(cut, &history)));
        let Ok(handle) = handle else {
            drop(saves);
            let mut guard = self.job.lock().unwrap();
            if Self::check(guard.as_ref(), Some(request.run)).is_ok()
                && let Some(job) = guard.as_mut()
                && job.replay.revision == revision
            {
                job.replay.abandon(postroll::INTERRUPTED);
            }
            return Err("replay writer unavailable");
        };
        saves.pending = Some(handle);
        saves.count += 1;
        Ok(revision)
    }
}

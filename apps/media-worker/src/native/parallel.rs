//! One native encoder per independent picture in multi-output sessions.
//! The programme retains control of dispatch. A worker never owns a feed.
use super::{Canvas, Message, Result, VideoEncoder};
use orange_program::video::Profile;
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError},
    thread,
    time::{Duration, Instant},
};

#[cfg(any(target_os = "macos", test))]
mod still;
#[cfg(test)]
mod tests;
#[cfg(any(target_os = "macos", test))]
pub(super) mod warm;

#[derive(Clone, Copy, Debug, serde::Serialize)]
struct Cost {
    sample_48k: u64,
    dispatch_us: u64,
    encode_us: u64,
    reused: bool,
    hardware: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    phases_us: Option<[u32; 3]>,
}
impl Cost {
    fn elapsed(self) -> u64 {
        self.dispatch_us.saturating_add(self.encode_us)
    }
}

/// Attribute both stages to the same submitted picture. An outstanding
/// codec call is counted only once its owner returns, even after a timeout.
#[derive(Default, serde::Serialize)]
pub(super) struct Timing {
    #[cfg(any(target_os = "macos", test))]
    #[serde(skip_serializing_if = "Option::is_none")]
    opening: Option<warm::Report>,
    replies: u64,
    reused: u64,
    reentries: u64,
    #[cfg(any(target_os = "macos", test))]
    deferred_joins: u64,
    hardware: Option<bool>,
    late: u64,
    peak: Option<Cost>,
    last_late: Option<Cost>,
}
impl Timing {
    fn observe(&mut self, cost: Cost, late: bool) {
        self.replies = self.replies.saturating_add(1);
        self.hardware = cost.hardware;
        if cost.reused && !late {
            self.reused = self.reused.saturating_add(1);
        }
        if self
            .peak
            .is_none_or(|previous| previous.elapsed() < cost.elapsed())
        {
            self.peak = Some(cost);
        }
        if late {
            self.late = self.late.saturating_add(1);
            self.last_late = Some(cost);
        }
    }
}

struct Request {
    #[cfg(any(target_os = "macos", test))]
    shifted: bool,
    #[cfg(any(target_os = "macos", test))]
    midpoint: bool,
    submitted: Instant,
    at: u64,
    pixels: Vec<u8>,
    key: bool,
    #[cfg(all(test, windows))]
    fault: u8,
}
enum Reply {
    Frame {
        at: u64,
        pixels: Vec<u8>,
        packets: Result<Vec<Message>>,
        #[cfg(any(target_os = "macos", test))]
        cycle: Option<Box<still::Cycle>>,
        cost: Cost,
    },
    Reopened(Message),
}
trait Codec {
    #[cfg(any(target_os = "macos", test))]
    fn prepare_midpoint(&mut self) {}
    #[cfg(any(target_os = "macos", test))]
    fn take_cycle(&mut self) -> Option<Box<still::Cycle>> {
        None
    }
    fn reused(&self) -> bool {
        false
    }
    fn hardware_active(&self) -> Option<bool> {
        None
    }
    fn phases_us(&self) -> Option<[u32; 3]> {
        None
    }
    fn header(&self) -> Result<Message>;
    fn compress(&mut self, pixels: &[u8], at: u64, key: bool) -> Result<Vec<Message>>;
}
impl Codec for VideoEncoder {
    #[cfg(target_os = "macos")]
    fn phases_us(&self) -> Option<[u32; 3]> {
        VideoEncoder::phases_us(self)
    }
    #[cfg(target_os = "macos")]
    fn hardware_active(&self) -> Option<bool> {
        self.accelerated()
    }
    fn header(&self) -> Result<Message> {
        self.header()
    }
    fn compress(&mut self, pixels: &[u8], at: u64, key: bool) -> Result<Vec<Message>> {
        self.frame_at(pixels, at, key)
    }
}
fn encode(codec: &mut impl Codec, request: &Request) -> Result<Vec<Message>> {
    #[cfg(all(test, windows))]
    match request.fault {
        1 => thread::sleep(Duration::from_millis(630)),
        2 => return Err("simulated local codec failure".into()),
        3 => thread::sleep(Duration::from_millis(70)),
        _ => {}
    }
    #[cfg(any(target_os = "macos", test))]
    if request.shifted {
        return warm::encode(codec, request);
    }
    #[cfg(any(target_os = "macos", test))]
    if request.midpoint {
        codec.prepare_midpoint();
    }
    codec.compress(&request.pixels, request.at, request.key)
}

// Reopen only on this same thread. A hung native call cannot accumulate
// replacement threads or queued input. Disconnect interrupts retry backoff.
fn run<C: Codec>(
    mut open: impl FnMut() -> Result<C>,
    init: SyncSender<Result<Message>>,
    requests: Receiver<Request>,
    results: SyncSender<Reply>,
) {
    let mut first = true;
    let mut delay = Duration::from_millis(200);
    loop {
        if !first {
            if !matches!(requests.recv_timeout(delay), Err(RecvTimeoutError::Timeout)) {
                return;
            }
            delay = (delay * 2).min(Duration::from_secs(4));
        }
        let (header, mut codec) = match open().and_then(|codec| Ok((codec.header()?, codec))) {
            Ok(pair) => pair,
            Err(error) if first => {
                let _ = init.send(Err(error));
                return;
            }
            Err(_) => continue,
        };
        if first {
            if init.send(Ok(header)).is_err() {
                return;
            }
            first = false;
        } else if results.send(Reply::Reopened(header)).is_err() {
            return;
        }
        loop {
            let Ok(request) = requests.recv() else { return };
            let started = Instant::now();
            let packets = encode(&mut codec, &request);
            let cost = Cost {
                sample_48k: request.at,
                dispatch_us: started
                    .saturating_duration_since(request.submitted)
                    .as_micros() as u64,
                encode_us: started.elapsed().as_micros() as u64,
                reused: codec.reused(),
                hardware: codec.hardware_active(),
                phases_us: codec.phases_us(),
            };
            let failed = packets.is_err();
            if results
                .send(Reply::Frame {
                    #[cfg(any(target_os = "macos", test))]
                    cycle: codec.take_cycle(),
                    at: request.at,
                    cost,
                    pixels: request.pixels,
                    packets,
                })
                .is_err()
            {
                return;
            }
            if failed {
                break;
            }
            delay = Duration::from_millis(200);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Miss {
    Late,
    Restarting,
    Closed,
    Order,
    NoKey,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum State {
    Idle,
    Waiting(u64, usize),
    #[cfg(any(target_os = "macos", test))]
    LateOpening,
    Late,
    Restarting,
    Closed,
}

pub(super) struct Lane {
    send: SyncSender<Request>,
    replies: Receiver<Reply>,
    state: State,
    next: u64,
    step: u64,
    refresh: bool,
    join: bool,
    #[cfg(any(target_os = "macos", test))]
    cache: still::Cache,
    #[cfg(any(target_os = "macos", test))]
    local: Option<(Message, Cost, bool)>,
    pub(super) header: Message,
    pub(super) timing: Timing,
    #[cfg(all(test, windows))]
    pub(super) fault: u8,
}
impl Lane {
    pub(super) fn open(profile: &Profile, canvas: Canvas) -> Result<Self> {
        let profile = profile.clone();
        let (w, h) = profile.resolution.size(canvas);
        Self::start(profile.rate.samples() as u64, move || {
            #[cfg(not(target_os = "macos"))]
            let codec = VideoEncoder::new(w, h, &profile)?;
            #[cfg(target_os = "macos")]
            let codec = still::Encoder::new(VideoEncoder::concurrent(w, h, &profile)?, &profile);
            Ok(codec)
        })
    }
    fn start<C: Codec>(
        step: u64,
        open: impl FnMut() -> Result<C> + Send + 'static,
    ) -> Result<Self> {
        let (init, ready) = mpsc::sync_channel(1);
        let (send, requests) = mpsc::sync_channel(1);
        let (results, replies) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("programme-video".into())
            .spawn(move || {
                #[cfg(target_os = "macos")]
                orange_capture::schedule_media_thread();
                run(open, init, requests, results)
            })?;
        let header = ready
            .recv_timeout(Duration::from_secs(12))
            .map_err(|_| "video encoder did not start")??;
        Ok(Self {
            send,
            replies,
            state: State::Idle,
            timing: Timing::default(),
            #[cfg(any(target_os = "macos", test))]
            cache: Default::default(),
            #[cfg(any(target_os = "macos", test))]
            local: None,
            next: 0,
            step,
            refresh: false,
            join: false,
            header,
            #[cfg(all(test, windows))]
            fault: 0,
        })
    }
    /// A subscriber needs an IDR for the current picture. Unlike recovery,
    /// a join does not invalidate a healthy decoder configuration.
    pub(super) fn request_join(&mut self) {
        self.join = true;
    }
    pub(super) fn request_keyframe(&mut self) {
        self.refresh = true;
    }
    fn reclaim(&mut self) {
        while !matches!(self.state, State::Idle | State::Waiting(..) | State::Closed) {
            self.state = match self.replies.try_recv() {
                #[cfg(any(target_os = "macos", test))]
                Ok(Reply::Frame { packets, .. }) if self.state == State::LateOpening => {
                    // Never count an abandoned preparation as programme media.
                    if packets.is_ok() {
                        State::Idle
                    } else {
                        State::Restarting
                    }
                }
                // This reply belongs to a discarded tick. Even an IDR could
                // expose the picture from before an emergency cover.
                Ok(Reply::Frame { packets, cost, .. }) if self.state == State::Late => {
                    self.timing.observe(cost, true);
                    if packets.is_ok() {
                        State::Idle
                    } else {
                        State::Restarting
                    }
                }
                Ok(Reply::Reopened(header)) if self.state == State::Restarting => {
                    self.header = header;
                    State::Idle
                }
                Err(TryRecvError::Empty) => return,
                _ => State::Closed,
            }
        }
    }
    pub(super) fn begin(&mut self, at: u64, pixels: &mut Vec<u8>) -> std::result::Result<(), Miss> {
        self.submit(
            at,
            pixels,
            #[cfg(any(target_os = "macos", test))]
            false,
        )
    }

    fn submit(
        &mut self,
        at: u64,
        pixels: &mut Vec<u8>,
        #[cfg(any(target_os = "macos", test))] midpoint: bool,
    ) -> std::result::Result<(), Miss> {
        self.reclaim();
        match self.state {
            State::Idle => {}
            State::Waiting(..) => return Err(Miss::Order),
            #[cfg(any(target_os = "macos", test))]
            State::LateOpening => return Err(Miss::Late),
            State::Late => return Err(Miss::Late),
            State::Restarting => return Err(Miss::Restarting),
            State::Closed => return Err(Miss::Closed),
        }
        if at < self.next || !at.is_multiple_of(self.step) {
            return Err(Miss::Order);
        }
        let len = pixels.len();
        let refresh = std::mem::take(&mut self.refresh) || at != self.next;
        let join = std::mem::take(&mut self.join);
        // A local return leaves the codec idle. Its next live submission
        // will skip codec time, requiring a new independently coded picture.
        #[cfg(any(target_os = "macos", test))]
        if refresh {
            self.cache = Default::default();
        } else {
            let started = Instant::now();
            if let Some((packet, restarted)) = self.cache.lookup(pixels, at, self.step, join) {
                let cost = Cost {
                    sample_48k: at,
                    dispatch_us: 0,
                    encode_us: started.elapsed().as_micros() as u64,
                    reused: true,
                    hardware: self.timing.hardware,
                    phases_us: None,
                };
                if join && matches!(&packet,Message::Video(_,data) if data.first()==Some(&0x27)) {
                    self.timing.deferred_joins = self.timing.deferred_joins.saturating_add(1);
                }
                self.local = Some((packet, cost, restarted));
                self.next = at + self.step;
                self.state = State::Waiting(at, len);
                return Ok(());
            }
        }
        let key = refresh || join;
        let request = Request {
            #[cfg(any(target_os = "macos", test))]
            shifted: self.timing.opening.is_some(),
            #[cfg(any(target_os = "macos", test))]
            midpoint,
            submitted: Instant::now(),
            at,
            pixels: std::mem::take(pixels),
            key,
            #[cfg(all(test, windows))]
            fault: std::mem::take(&mut self.fault),
        };
        if let Err(error) = self.send.try_send(request) {
            *pixels = match error {
                mpsc::TrySendError::Full(frame) | mpsc::TrySendError::Disconnected(frame) => {
                    frame.pixels
                }
            };
            self.state = State::Closed;
            return Err(Miss::Closed);
        }
        self.next = at + self.step;
        self.state = State::Waiting(at, len);
        Ok(())
    }
    // Only a private file may collect the preceding tick, and only
    // before another begin(). Its returned pixels must never overwrite
    // the next picture that has already been composed.
    pub(super) fn finish_previous(
        &mut self,
        at: u64,
        until: Instant,
    ) -> std::result::Result<Vec<Message>, Miss> {
        if self.state != State::Late || at.checked_add(self.step) != Some(self.next) {
            return Err(Miss::Order);
        }
        self.state = State::Waiting(at, 0);
        self.finish(at, &mut Vec::new(), until)
    }
    pub(super) fn finish(
        &mut self,
        at: u64,
        pixels: &mut Vec<u8>,
        until: Instant,
    ) -> std::result::Result<Vec<Message>, Miss> {
        let State::Waiting(sample, len) = self.state else {
            return Err(Miss::Order);
        };
        if sample != at {
            return Err(Miss::Order);
        }
        #[cfg(any(target_os = "macos", test))]
        if let Some((packet, cost, restarted)) = self.local.take() {
            self.timing.reentries = self.timing.reentries.saturating_add(u64::from(restarted));
            self.state = State::Idle;
            self.timing.observe(cost, false);
            return Ok(vec![packet]);
        }
        let reply = self
            .replies
            .recv_timeout(until.saturating_duration_since(Instant::now()));
        match reply {
            Ok(Reply::Frame {
                at: returned,
                #[cfg(any(target_os = "macos", test))]
                cycle,
                pixels: buffer,
                packets,
                cost,
            }) if returned == at => {
                #[cfg(any(target_os = "macos", test))]
                {
                    if let Ok(frames) = &packets {
                        self.cache.encoded(frames, cycle);
                    } else {
                        self.cache = Default::default();
                    }
                }
                self.timing.observe(cost, false);
                *pixels = buffer;
                self.state = State::Idle;
                packets.map_err(|_| {
                    self.state = State::Restarting;
                    Miss::Restarting
                })
            }
            other => {
                // Replace the one buffer still in flight, only on the first
                // missed tick. Later ticks just poll the old request.
                #[cfg(any(target_os = "macos", test))]
                {
                    self.cache = Default::default();
                }
                pixels.resize(len, 0);
                if matches!(other, Err(RecvTimeoutError::Timeout)) {
                    self.state = State::Late;
                    Err(Miss::Late)
                } else {
                    self.state = State::Closed;
                    Err(Miss::Closed)
                }
            }
        }
    }
}

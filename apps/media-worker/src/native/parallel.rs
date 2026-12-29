//! One native encoder per independent picture in multi-output sessions.
//! The programme retains control of dispatch. A worker never owns a feed.
use super::{Canvas, Message, Result, VideoEncoder};
use orange_program::video::Profile;
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError},
    thread,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

struct Request {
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
    },
    Reopened(Message),
}
trait Codec {
    fn header(&self) -> Result<Message>;
    fn compress(&mut self, pixels: &[u8], at: u64, key: bool) -> Result<Vec<Message>>;
}
impl Codec for VideoEncoder {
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
        _ => {}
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
            let packets = encode(&mut codec, &request);
            let failed = packets.is_err();
            if results
                .send(Reply::Frame {
                    at: request.at,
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
    pub(super) header: Message,
    #[cfg(all(test, windows))]
    pub(super) fault: u8,
}
impl Lane {
    pub(super) fn open(profile: &Profile, canvas: Canvas) -> Result<Self> {
        let profile = profile.clone();
        let (w, h) = profile.resolution.size(canvas);
        Self::start(profile.rate.samples() as u64, move || {
            VideoEncoder::new(w, h, &profile)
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
            .spawn(move || run(open, init, requests, results))?;
        let header = ready
            .recv_timeout(Duration::from_secs(12))
            .map_err(|_| "video encoder did not start")??;
        Ok(Self {
            send,
            replies,
            state: State::Idle,
            next: 0,
            step,
            refresh: false,
            header,
            #[cfg(all(test, windows))]
            fault: 0,
        })
    }
    pub(super) fn request_keyframe(&mut self) {
        self.refresh = true;
    }
    fn reclaim(&mut self) {
        while matches!(self.state, State::Late | State::Restarting) {
            self.state = match self.replies.try_recv() {
                // This reply belongs to a discarded tick. Even an IDR could
                // expose the picture from before an emergency cover.
                Ok(Reply::Frame { packets, .. }) if self.state == State::Late => {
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
        self.reclaim();
        match self.state {
            State::Idle => {}
            State::Waiting(..) => return Err(Miss::Order),
            State::Late => return Err(Miss::Late),
            State::Restarting => return Err(Miss::Restarting),
            State::Closed => return Err(Miss::Closed),
        }
        if at < self.next || !at.is_multiple_of(self.step) {
            return Err(Miss::Order);
        }
        let len = pixels.len();
        let request = Request {
            at,
            pixels: std::mem::take(pixels),
            key: std::mem::take(&mut self.refresh) || at != self.next,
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
        let reply = self
            .replies
            .recv_timeout(until.saturating_duration_since(Instant::now()));
        match reply {
            Ok(Reply::Frame {
                at: returned,
                pixels: buffer,
                packets,
            }) if returned == at => {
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

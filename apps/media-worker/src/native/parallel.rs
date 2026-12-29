//! One additional native encoder per independent secondary picture. All
//! platform objects stay on their creating thread. The programme owns the
//! feeds, timestamps and AAC. No new frame enters until this one returns.
use super::{Canvas, Message, Result, VideoEncoder};
use orange_program::video::Profile;
use std::{
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::Duration,
};

#[cfg(test)]
mod tests;

struct Request {
    at: u64,
    pixels: Vec<u8>,
    key: bool,
}
struct Reply {
    at: u64,
    pixels: Vec<u8>,
    packets: Result<Vec<Message>>,
}

trait Codec {
    fn header(&self) -> Result<Message>;
    fn compress(&mut self, pixels: &[u8], key: bool) -> Result<Vec<Message>>;
}
impl Codec for VideoEncoder {
    fn header(&self) -> Result<Message> {
        self.header()
    }
    fn compress(&mut self, pixels: &[u8], key: bool) -> Result<Vec<Message>> {
        if key {
            self.request_keyframe();
        }
        self.frame(pixels)
    }
}

pub(super) struct Lane {
    send: SyncSender<Request>,
    replies: Receiver<Reply>,
    pending: Option<(u64, usize)>,
    next: u64,
    step: u64,
    refresh: bool,
}
impl Lane {
    pub(super) fn open(profile: &Profile, canvas: Canvas) -> Result<(Self, Message)> {
        let profile = profile.clone();
        let (w, h) = profile.resolution.size(canvas);
        Self::start(profile.rate.samples() as u64, move || {
            VideoEncoder::new(w, h, &profile)
        })
    }

    fn start<C: Codec>(
        step: u64,
        open: impl FnOnce() -> Result<C> + Send + 'static,
    ) -> Result<(Self, Message)> {
        let (init, ready) = mpsc::sync_channel(1);
        let (send, requests) = mpsc::sync_channel::<Request>(1);
        let (results, replies) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("programme-video".into())
            .spawn(move || {
                let mut codec = match open() {
                    Ok(codec) => codec,
                    Err(error) => {
                        let _ = init.send(Err(error));
                        return;
                    }
                };
                if init.send(codec.header()).is_err() {
                    return;
                }
                while let Ok(Request { at, pixels, key }) = requests.recv() {
                    let packets = codec.compress(&pixels, key);
                    let failed = packets.is_err();
                    if results
                        .send(Reply {
                            at,
                            pixels,
                            packets,
                        })
                        .is_err()
                        || failed
                    {
                        break;
                    }
                }
            })?;
        let header = ready
            .recv_timeout(Duration::from_secs(12))
            .map_err(|_| "video encoder did not start")??;
        Ok((
            Self {
                send,
                replies,
                pending: None,
                next: 0,
                step,
                refresh: false,
            },
            header,
        ))
    }
    pub(super) fn request_keyframe(&mut self) {
        self.refresh = true;
    }
    pub(super) fn begin(&mut self, at: u64, pixels: &mut Vec<u8>) -> Result<()> {
        if self.pending.is_some() || at != self.next {
            return Err("unexpected video submission".into());
        }
        let len = pixels.len();
        let request = Request {
            at,
            pixels: std::mem::take(pixels),
            key: std::mem::take(&mut self.refresh),
        };
        if let Err(error) = self.send.try_send(request) {
            *pixels = match error {
                mpsc::TrySendError::Full(frame) | mpsc::TrySendError::Disconnected(frame) => {
                    frame.pixels
                }
            };
            return Err("video encoder stopped".into());
        }
        self.pending = Some((at, len));
        Ok(())
    }
    pub(super) fn finish(&mut self, at: u64, pixels: &mut Vec<u8>) -> Result<Vec<Message>> {
        let Some((_, len)) = self.pending.filter(|(sample, _)| *sample == at) else {
            return Err("missing video submission".into());
        };
        let reply = self
            .replies
            .recv_timeout(Duration::from_secs(4))
            .map_err(|_| {
                // A failed recording-only branch can still have a preview on the next tick.
                pixels.resize(len, 0);
                "video encoder did not return a frame"
            })?;
        *pixels = reply.pixels;
        if reply.at != at {
            return Err("unexpected video completion".into());
        }
        self.pending = None;
        self.next = at + self.step;
        reply.packets
    }
}

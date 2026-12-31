//! Keep a slow native picture encoder from stalling the other outputs.
//! The public and clean pictures may have the same canvas, never the same feed.
use super::{
    Canvas, Feed, Message, Result,
    parallel::{self, Miss},
};
use crate::monitor;
use orange_program::video::Profile;
use serde_json::{Value, json};
use std::time::Instant;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Programme,
    Recording,
    Clean,
}
impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::Programme => "programme",
            Self::Recording => "recording",
            Self::Clean => "clean",
        }
    }
}
#[cfg(all(test, windows))]
pub(crate) static CLEAN_FAULT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
#[cfg(all(test, windows))]
pub(crate) static TALL_FAULT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
#[cfg(all(test, windows))]
pub(crate) static WIDE_FAULT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub(super) struct Lane {
    pub(super) codec: parallel::Lane,
    canvas: Canvas,
    role: Role,
    blocked: Option<Miss>,
    gap: Option<Instant>,
    missed: u64,
    count: u64,
    last_ms: u64,
    cause: &'static str,
}
fn recovery_key(packets: &[Message], sample: u64) -> bool {
    matches!(packets,[Message::Video(ts,bytes)] if *ts==(sample/48) as u32 && bytes.starts_with(&[0x17,1]))
}

impl Lane {
    pub(super) fn open(profile: &Profile, canvas: Canvas, role: Role) -> Result<(Self, Message)> {
        let codec = parallel::Lane::open(profile, canvas)?;
        let header = codec.header.clone();
        Ok((
            Self {
                codec,
                canvas,
                role,
                blocked: None,
                gap: None,
                missed: 0,
                count: 0,
                last_ms: 0,
                cause: "",
            },
            header,
        ))
    }
    pub(super) fn request_keyframe(&mut self) {
        self.codec.request_keyframe();
    }
    pub(super) fn request_join(&mut self) {
        self.codec.request_join();
    }
    pub(super) fn begin(&mut self, at: u64, pixels: &mut Vec<u8>) {
        #[cfg(all(test, windows))]
        if self.gap.is_none() {
            let fault = match self.role {
                Role::Clean => Some(&CLEAN_FAULT),
                Role::Programme if self.canvas == Canvas::Portrait => Some(&TALL_FAULT),
                Role::Programme => Some(&WIDE_FAULT),
                _ => None,
            };
            if let Some(fault) = fault {
                self.codec.fault = fault.swap(0, std::sync::atomic::Ordering::SeqCst);
            }
        }
        if self.gap.is_some() {
            self.codec.request_keyframe();
        }
        self.blocked = self.codec.begin(at, pixels).err();
    }
    pub(super) fn recovering(&self) -> bool {
        self.gap.is_some()
    }
    pub(super) fn status(&self) -> Value {
        json!({"canvas":self.canvas,"role":self.role.name(),"cause":self.cause,"gaps":self.count,"skipped":self.missed,
            "timing":self.codec.timing,
            "recovering":self.recovering(),"closed":self.blocked==Some(Miss::Closed),
            "duration_ms":self.gap.map_or(self.last_ms,|t|t.elapsed().as_millis() as u64)})
    }
    fn miss(&mut self, why: Miss, feed: &Feed) {
        let first = self.gap.is_none();
        feed.encoder_gap(first);
        self.missed += 1;
        self.blocked = Some(why);
        if first {
            self.cause = match why {
                Miss::Late => "timeout",
                Miss::Restarting => "encoder_error",
                Miss::Closed => "closed",
                Miss::NoKey => "no_keyframe",
                Miss::Order => "order",
            };
            self.gap = Some(Instant::now());
            self.count += 1;
            monitor::report(json!({"encoder_event":self.status()}));
        }
    }
    pub(super) fn finish(
        &mut self,
        until: Instant,
        feed: &Feed,
        at: u64,
        pixels: &mut Vec<u8>,
        pcm: &[i16],
    ) -> Result<bool> {
        let packets = match self
            .blocked
            .map_or_else(|| self.codec.finish(at, pixels, until), Err)
        {
            Ok(packets) => packets,
            Err(why) => {
                self.miss(why, feed);
                return Ok(false);
            }
        };
        if self.recovering() {
            if !recovery_key(&packets, at) {
                self.miss(Miss::NoKey, feed);
                return Ok(false);
            }
            let Message::Video(_, header) = &self.codec.header else {
                return Err("missing AVC recovery header".into());
            };
            feed.send(Message::Video((at / 48) as u32, header.clone()))?;
        }
        for packet in packets {
            feed.native_picture(packet, at, pcm)?;
        }
        if let Some(start) = self.gap.take() {
            self.last_ms = start.elapsed().as_millis() as u64;
            monitor::report(json!({"encoder_event":self.status()}));
        }
        Ok(true)
    }
}

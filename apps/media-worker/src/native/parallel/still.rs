//! Collect a bounded, independently decodable second on the codec thread.
//! The programme lane alone decides when to reuse a completed group.
mod cache;
pub(super) use cache::Cache;
mod history;
use super::{Codec, Message, Profile, Result};
use bytes::Bytes;

#[cfg(test)]
mod decode;
#[cfg(test)]
mod tests;

const SECOND: u64 = crate::encode::RATE as u64;

#[derive(Default)]
pub(super) struct Cycle {
    history: history::History,
    group: Vec<Bytes>,
    // A still first seen after a cut can span the next second boundary.
    // The two independent chains begin at this phase and at frame zero.
    split: usize,
    // Two verified entry points in an unrotated moving opening.
    midpoint: bool,
    limit: usize,
}

impl Cycle {
    pub(super) fn repeat(&mut self, pixels: &[u8], at: u64, step: u64) -> Option<Message> {
        let index = ((at % SECOND) / step) as usize;
        self.history
            .matches(index, pixels)
            .then(|| Message::Video((at / 48) as u32, self.group[index].clone()))
    }
}

pub(super) struct Encoder<C> {
    codec: C,
    step: u64,
    next: u64,
    max_bytes: usize,
    bytes: usize,
    cycle: Cycle,
    reused: bool,
}

impl<C> Encoder<C> {
    pub(super) fn new(codec: C, profile: &Profile) -> Self {
        Self {
            codec,
            step: profile.rate.samples() as u64,
            next: 0,
            // Do not repeat an oversized keyframe burst on every second.
            max_bytes: profile.bitrate_kbps as usize * 125,
            bytes: 0,
            cycle: Cycle::default(),
            reused: false,
        }
    }

    fn discard(&mut self) {
        self.cycle = Cycle::default();
        self.bytes = 0;
    }

    // Both native packetizers derive the key flag from the actual IDR NAL.
    // A header, reordered picture or delayed output is never eligible.
    fn picture(packets: &[Message], ms: u32, key: bool) -> Option<&Bytes> {
        match packets {
            [Message::Video(t, data)]
                if *t == ms
                    && data.len() > 5
                    && data.starts_with(&[if key { 0x17 } else { 0x27 }, 1, 0, 0, 0]) =>
            {
                Some(data)
            }
            _ => None,
        }
    }
}

impl<C: Codec> Codec for Encoder<C> {
    fn prepare_midpoint(&mut self) {
        // Only a real, ordered first half with changing pixels needs a
        // second IDR. A completely hidden pattern keeps normal still joins.
        self.cycle.midpoint = self.cycle.split == 0
            && self.cycle.group.len() == (SECOND / self.step / 2) as usize
            && !self.cycle.history.still();
    }
    fn header(&self) -> Result<Message> {
        self.codec.header()
    }
    fn phases_us(&self) -> Option<[u32; 3]> {
        if self.reused {
            None
        } else {
            self.codec.phases_us()
        }
    }
    fn hardware_active(&self) -> Option<bool> {
        self.codec.hardware_active()
    }
    fn take_cycle(&mut self) -> Option<Box<Cycle>> {
        if self.cycle.group.len() != (SECOND / self.step) as usize {
            return None;
        }
        self.bytes = 0;
        self.cycle.limit = self.max_bytes;
        Some(Box::new(std::mem::take(&mut self.cycle)))
    }
    fn reused(&self) -> bool {
        self.reused
    }

    fn compress(&mut self, pixels: &[u8], at: u64, key: bool) -> Result<Vec<Message>> {
        if at < self.next || !at.is_multiple_of(self.step) {
            return Err("invalid still picture clock".into());
        }
        let discontinuity = at != self.next;
        let after_reuse = discontinuity && self.next != 0 && !key;
        self.next = at.checked_add(self.step).ok_or("picture clock overflow")?;
        if key || discontinuity {
            self.discard();
        }
        if self.cycle.group.len() == (SECOND / self.step) as usize {
            if let Some(packet) = self.cycle.repeat(pixels, at, self.step) {
                self.reused = true;
                return Ok(vec![packet]);
            }
            self.discard();
        }
        let index = ((at % SECOND) / self.step) as usize;
        let ms = (at / 48) as u32;

        // During reuse the decoder followed the cached GOP and the native
        // codec did not advance. No prediction may cross back into live video.
        let frames = (SECOND / self.step) as usize;
        let midpoint = self.cycle.midpoint && index == frames / 2;
        let resuming = std::mem::take(&mut self.reused);
        let packets = self.codec.compress(
            pixels,
            at,
            key || index == 0 || midpoint || discontinuity || resuming,
        )?;
        if (resuming || discontinuity) && Self::picture(&packets, ms, true).is_none() {
            return Err("missing IDR after video reuse or discontinuity".into());
        }
        if after_reuse && index >= 2 && index + 1 < frames {
            self.cycle.split = index;
        }
        // Only identical pixels can join two independent prediction chains.
        // If motion arrives on a whole second, start a normal cycle there.
        if self.cycle.split != 0
            && !self.cycle.group.is_empty()
            && !self.cycle.history.matches(0, pixels)
        {
            self.discard();
        }
        let split = self.cycle.split;
        if index == (split + self.cycle.group.len()) % frames && !pixels.is_empty() {
            if let Some(data) =
                Self::picture(&packets, ms, index == 0 || index == split || midpoint)
                && data.len() <= self.max_bytes.saturating_sub(self.bytes)
                && self.cycle.history.record(pixels)
            {
                self.bytes += data.len();
                self.cycle.group.push(data.clone());
                if split != 0 && self.cycle.group.len() == frames {
                    // Phase order changes only at an actual IDR. The pixel
                    // history needs no rotation because every frame matched.
                    self.cycle.group.rotate_right(split);
                }
            } else {
                self.discard();
            }
        }
        Ok(packets)
    }
}

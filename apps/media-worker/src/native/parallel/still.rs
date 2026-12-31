//! Reuse only an entire self-contained second of a perfectly still picture.
//! This runs on the encoder thread. The programme still dispatches every
//! tick and owns all audio, emergency covers, delivery and loss accounting.
use super::{Codec, Message, Profile, Result};
use bytes::Bytes;

#[cfg(test)]
mod decode;
#[cfg(test)]
mod tests;

const SECOND: u64 = crate::encode::RATE as u64;

pub(super) struct Encoder<C> {
    codec: C,
    step: u64,
    next: u64,
    max_bytes: usize,
    bytes: usize,
    pixels: Vec<u8>,
    group: Vec<Bytes>,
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
            pixels: Vec::new(),
            group: Vec::with_capacity(profile.rate.fps() as usize),
            reused: false,
        }
    }

    fn discard(&mut self) {
        self.group.clear();
        self.pixels.clear();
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
    fn header(&self) -> Result<Message> {
        self.codec.header()
    }
    fn hardware_active(&self) -> Option<bool> {
        self.codec.hardware_active()
    }
    fn reused(&self) -> bool {
        self.reused
    }

    fn compress(&mut self, pixels: &[u8], at: u64, key: bool) -> Result<Vec<Message>> {
        if at < self.next || !at.is_multiple_of(self.step) {
            return Err("invalid still picture clock".into());
        }
        let discontinuity = at != self.next;
        self.next = at.checked_add(self.step).ok_or("picture clock overflow")?;
        let index = ((at % SECOND) / self.step) as usize;
        let ms = (at / 48) as u32;
        // Equality includes every channel and pixel, including small overlays.
        // Retain no keys across an explicit refresh or missing input tick.
        if key || discontinuity || (!self.group.is_empty() && pixels != self.pixels) {
            self.discard();
        }
        if self.group.len() == (SECOND / self.step) as usize {
            self.reused = true;
            return Ok(vec![Message::Video(ms, self.group[index].clone())]);
        }

        // During reuse the decoder followed the cached GOP and the native
        // codec did not advance. No prediction may cross back into live video.
        let resuming = std::mem::take(&mut self.reused);
        let packets = self
            .codec
            .compress(pixels, at, key || discontinuity || resuming)?;
        if resuming && Self::picture(&packets, ms, true).is_none() {
            return Err("missing IDR after static video".into());
        }
        if index == self.group.len() && !pixels.is_empty() {
            if let Some(data) = Self::picture(&packets, ms, index == 0)
                && data.len() <= self.max_bytes.saturating_sub(self.bytes)
            {
                if index == 0 {
                    self.pixels.extend_from_slice(pixels);
                }
                self.bytes += data.len();
                self.group.push(data.clone());
            } else {
                self.discard();
            }
        }
        Ok(packets)
    }
}

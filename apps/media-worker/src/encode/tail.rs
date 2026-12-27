//! Recorder-only PCM from the exact video blocks accepted by a recording.
//! The writer can complete a cut while the live encoder keeps its own clock.
use super::{AudioEncoder, Message, Result};
use std::collections::VecDeque;

const AAC: u64 = 1024;
const HISTORY: usize = 12 * 1024;

/// End is exclusive. Converting to the last packet start avoids rounding
/// up to a wholly silent packet at exact AAC boundaries.
pub(super) fn after_end(timestamp: u32, end: u64) -> bool {
    let last = ((end.saturating_sub(1) / AAC) * AAC / 48) as u32;
    end == 0 || timestamp.wrapping_sub(last) as i32 > 1
}

#[derive(Default, Clone)]
pub(crate) struct RecordingTail {
    start: u64,
    pcm: VecDeque<i16>,
    last_packet: Option<u32>,
}
impl RecordingTail {
    pub fn size(&self) -> usize {
        self.pcm.len() * std::mem::size_of::<i16>()
    }
    fn end(&self) -> u64 {
        self.start + self.pcm.len() as u64
    }

    /// Called under the recording admission lock, only for the recording
    /// canvas. Never keep samples from a different part after a pause.
    pub fn picture(&mut self, at: u64, pcm: &[i16]) {
        if self.pcm.is_empty() || self.end() != at {
            self.pcm.clear();
            self.last_packet = None;
            self.start = at / AAC * AAC;
            self.pcm.resize((at - self.start) as usize, 0);
        }
        self.pcm.extend(pcm);
        if self.pcm.len() > HISTORY {
            let drop = (self.pcm.len() - HISTORY) / 1024 * 1024;
            self.pcm.drain(..drop);
            self.start += drop as u64;
        }
    }
    pub fn audio(&mut self, ms: u32) {
        if !self.pcm.is_empty() {
            self.last_packet = Some(ms)
        }
    }
    pub fn silence_pending(&mut self) {
        self.pcm.iter_mut().for_each(|v| *v = 0);
    }
    pub fn pending(&self) -> bool {
        !self.pcm.is_empty()
            && self.last_packet.is_none_or(|ms| {
                let last = ((self.end() - 1) / AAC * AAC / 48) as u32;
                (last.wrapping_sub(ms) as i32) > 1
            })
    }

    /// Only called on a file writer. Replay a short aligned prefix to
    /// prime the filter bank and drop every packet that was already queued.
    pub fn finish(mut self, header: &[u8]) -> Result<Vec<Message>> {
        let end = self.end();
        let mut encoder = AudioEncoder::new()?;
        if !matches!(encoder.header()?,Message::Audio(_,data) if data.as_ref()==header) {
            return Err("recording AAC tail configuration changed".into());
        }
        encoder.audio_sample = self.start;
        // frame() consumes whole 48 kHz blocks independent of the video
        // frame rate. Pad only this frozen copy, never read future input.
        const BLOCK: usize = super::FRAME_SAMPLES;
        let padded = self.pcm.len().div_ceil(BLOCK) * BLOCK;
        self.pcm.resize(padded + 8 * BLOCK, 0);
        let mut result = Vec::new();
        for block in self.pcm.make_contiguous().as_chunks::<BLOCK>().0 {
            for packet in encoder.frame(block)? {
                let Message::Audio(ms, _) = &packet else {
                    return Err("invalid recording tail".into());
                };
                if after_end(*ms, end) {
                    return Ok(result);
                }
                if self
                    .last_packet
                    .is_none_or(|last| (ms.wrapping_sub(last) as i32) > 1)
                {
                    self.last_packet = Some(*ms);
                    result.push(packet);
                }
            }
        }
        Err("recording AAC encoder did not reach the cut".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_and_aligned_packet_boundaries_survive_timestamp_wrap() {
        for base in [0, (u64::from(u32::MAX) * 48).div_ceil(AAC) * AAC] {
            let at = |n: u64| ((base + n * AAC) / 48) as u32;
            assert!(after_end(at(0), base));
            assert!(!after_end(at(0), base + 1));
            assert!(after_end(at(1), base + AAC));
            assert!(!after_end(at(1), base + AAC + 1));
            assert!(after_end(at(2), base + AAC + 1));
        }
    }
    #[test]
    fn retained_samples_are_bounded_aligned_and_cleared_on_discontinuity() {
        for n in [1600, 1920] {
            let mut tail = RecordingTail::default();
            for i in 0..1000 {
                tail.picture(i * n, &vec![600; n as usize]);
                assert!(tail.pcm.len() < HISTORY + 1024);
                assert_eq!(tail.end(), (i + 1) * n);
                assert!(tail.start.is_multiple_of(AAC));
            }
            assert!(tail.pending());
            tail.audio(((tail.end() - 1) / AAC * AAC / 48) as u32);
            assert!(!tail.pending());
            tail.picture(123, &[400; 1600]);
            assert_eq!(tail.start, 0);
            assert_eq!(tail.end(), 1723);
            assert!(tail.pcm.iter().take(123).all(|v| *v == 0));
            assert!(tail.pcm.iter().skip(123).all(|v| *v == 400));
            assert!(tail.pending());
            tail.silence_pending();
            assert!(tail.pcm.iter().all(|v| *v == 0));
        }
    }
}

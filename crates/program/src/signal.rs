//! Device-independent timing and a deterministic calibration source.
use crate::canvas::Canvas;
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

pub const SAMPLE_RATE: u32 = 48_000;

/// Timestamp at the beginning of a frame. Compute from the absolute index to
/// avoid accumulating rounding errors when the sample rate isn't divisible by fps.
pub fn frame_sample(frame: u64, fps: NonZeroU32) -> Option<u64> {
    (u128::from(frame) * u128::from(SAMPLE_RATE) / u128::from(fps.get()))
        .try_into()
        .ok()
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestPattern {
    /// Opt in to a short 1 kHz pulse aligned with each white flash.
    #[serde(default)]
    pub tone: bool,
}

const SECOND: u64 = SAMPLE_RATE as u64;
const FLASH: u64 = SECOND / 25;

impl TestPattern {
    pub fn audio(&self, start: u64, pcm: &mut [i16]) {
        pcm.fill(0);
        if !self.tone {
            return;
        }
        for (i, sample) in pcm.iter_mut().enumerate() {
            let t = (start % SECOND + i as u64) % SECOND;
            if t < FLASH {
                let phase = (t % 48) as f32 * std::f32::consts::TAU / 48.;
                *sample = (phase.sin() * 4096.).round() as i16;
            }
        }
    }

    /// Fill one RGBA8 canvas. Colour bars occupy the top 3/4, with a
    /// one-second sweep and a flash band below for checking sync at the receiver.
    pub fn paint(&self, canvas: Canvas, start: u64, rgba: &mut [u8]) {
        self.paint_size(canvas.size(), start, rgba);
    }

    pub fn preview(&self, canvas: Canvas, start: u64) -> Vec<u8> {
        let (w, h) = canvas.size();
        let size = (w / 4, h / 4);
        let mut pixels = vec![0; (size.0 * size.1 * 4) as usize];
        self.paint_size(size, start, &mut pixels);
        pixels
    }

    pub(crate) fn paint_size(&self, (w, h): (u32, u32), start: u64, rgba: &mut [u8]) {
        const BARS: [[u8; 4]; 8] = [
            [225, 225, 225, 255],
            [225, 225, 16, 255],
            [16, 225, 225, 255],
            [16, 225, 16, 255],
            [225, 16, 225, 255],
            [225, 16, 16, 255],
            [16, 16, 225, 255],
            [16, 16, 16, 255],
        ];
        let (w, h) = (w as usize, h as usize);
        let stride = w * 4;
        assert_eq!(rgba.len(), stride * h);
        let t = start % SECOND;
        let cursor = (t * w as u64 / SECOND) as usize;
        for (top, bottom) in [(0, h * 3 / 4), (h * 3 / 4, h * 7 / 8), (h * 7 / 8, h)] {
            let (row, rest) = rgba[top * stride..bottom * stride].split_at_mut(stride);
            for (x, dest) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let colour = if top == 0 {
                    BARS[x * BARS.len() / w]
                } else if bottom == h {
                    if t < FLASH { BARS[0] } else { BARS[7] }
                } else if (cursor..cursor + w / 32).contains(&x) {
                    [255, 108, 0, 255]
                } else {
                    [40, 40, 40, 255]
                };
                *dest = colour;
            }
            for line in rest.chunks_exact_mut(stride) {
                line.copy_from_slice(row);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minute_boundaries_never_drift() {
        for fps in [25, 30, 59, 60] {
            let rate = NonZeroU32::new(fps).unwrap();
            let mut end = 0;
            for frame in 1..=u64::from(fps) * 60 {
                let next = frame_sample(frame, rate).unwrap();
                assert!((next - end).abs_diff(u64::from(SAMPLE_RATE / fps)) <= 1);
                end = next;
            }
            assert_eq!(end, 2_880_000);
        }
        assert_eq!(frame_sample(u64::MAX, NonZeroU32::MIN), None);
    }

    #[test]
    fn tone_is_opt_in_and_independent_of_chunk_boundaries() {
        let mut audio = [1; 2200];
        TestPattern::default().audio(SECOND - 120, &mut audio);
        assert!(audio.iter().all(|&s| s == 0));
        let signal = TestPattern { tone: true };
        signal.audio(SECOND - 120, &mut audio);
        assert!(audio[..120].iter().all(|&s| s == 0));
        assert_eq!(audio[132], 4096);
        assert!(audio[2040..].iter().all(|&s| s == 0));
        let mut other = [0; 2200];
        for (i, chunk) in other.chunks_mut(217).enumerate() {
            signal.audio(SECOND - 120 + i as u64 * 217, chunk);
        }
        assert_eq!(audio, other);
    }

    #[test]
    fn both_canvases_flash_at_the_audio_boundary() {
        let signal = TestPattern::default();
        for canvas in [Canvas::Landscape, Canvas::Portrait] {
            let (w, h) = canvas.size();
            let mut frame = vec![0; (w * h * 4) as usize];
            for (start, white) in [(SECOND - 1, false), (SECOND, true), (SECOND + FLASH, false)] {
                signal.paint(canvas, start, &mut frame);
                assert_eq!(frame[frame.len() - 4] > 200, white);
                assert_eq!(frame[0..4], [225, 225, 225, 255]);
                assert_eq!(frame[(w as usize - 1) * 4], 16);
            }
        }
    }
}

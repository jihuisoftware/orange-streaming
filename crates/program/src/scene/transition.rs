//! The transition clock runs on programme samples, never render wall time.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    #[default]
    Cut,
    Dissolve,
    FadeBlack,
    WipeRight,
    WipeLeft,
}
impl Effect {
    pub const ALL: [Self; 5] = [
        Self::Cut,
        Self::Dissolve,
        Self::FadeBlack,
        Self::WipeRight,
        Self::WipeLeft,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Cut => "直接切换",
            Self::Dissolve => "交叉淡化",
            Self::FadeBlack => "淡出到黑场",
            Self::WipeRight => "向右擦除",
            Self::WipeLeft => "向左擦除",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub effect: Effect,
    pub duration_ms: u16,
}
impl Transition {
    pub const MIN_MS: u16 = 120;
    pub const MAX_MS: u16 = 2000;
    pub const STEP_MS: u16 = 40;
    pub fn validate(self) -> Result<(), &'static str> {
        match self.effect {
            Effect::Cut if self.duration_ms == 0 => Ok(()),
            Effect::Cut => Err("direct cut must have zero duration"),
            _ if (Self::MIN_MS..=Self::MAX_MS).contains(&self.duration_ms)
                && self.duration_ms.is_multiple_of(Self::STEP_MS) =>
            {
                Ok(())
            }
            _ => Err("invalid transition duration"),
        }
    }
    pub fn samples(self) -> u64 {
        u64::from(self.duration_ms) * 48
    }
    /// Linear crossfade at sample resolution, so a shared signal has unity gain.
    /// Microphone, loopback and host voice are added only after this operation.
    pub fn mix(self, elapsed: u64, old: &[i32], next: &mut [i32]) {
        let duration = self.samples();
        if elapsed >= duration {
            return;
        }
        for (i, (a, b)) in old.iter().zip(next).enumerate() {
            let t = elapsed + i as u64;
            if t >= duration {
                break;
            }
            let v = i64::from(*a) * (duration - t) as i64 + i64::from(*b) * t as i64;
            *b = (v / duration as i64) as i32;
        }
    }
    /// Both inputs are fully composited opaque RGBA8. A single scratch image
    /// can be reused for either canvas. The result replaces the incoming image.
    pub fn paint(self, elapsed: u64, width: usize, old: &[u8], next: &mut [u8]) {
        self.paint_at(elapsed, width, old, next, Default::default());
    }
    pub fn paint_at(
        self,
        elapsed: u64,
        width: usize,
        old: &[u8],
        next: &mut [u8],
        rate: crate::video::Rate,
    ) {
        let duration = self.samples();
        if elapsed >= duration {
            return;
        }
        assert_eq!(old.len(), next.len());
        match self.effect {
            Effect::Cut => {}
            Effect::WipeRight | Effect::WipeLeft => {
                let edge = (width as u64 * elapsed / duration) as usize;
                let range = if self.effect == Effect::WipeRight {
                    edge * 4..width * 4
                } else {
                    0..(width - edge) * 4
                };
                for (a, b) in old
                    .chunks_exact(width * 4)
                    .zip(next.chunks_exact_mut(width * 4))
                {
                    b[range.clone()].copy_from_slice(&a[range.clone()]);
                }
            }
            Effect::Dissolve => {
                let gain = ((elapsed * 256 + duration / 2) / duration) as u16;
                for (a, b) in old.iter().zip(next) {
                    *b = ((u16::from(*a) * (256 - gain) + u16::from(*b) * gain + 128) >> 8) as u8;
                }
            }
            Effect::FadeBlack => {
                // An odd frame count (including the default 600 ms) would
                // otherwise place black between two actual output frames.
                let frame = rate.samples() as u64;
                let middle = (duration / 2).div_ceil(frame) * frame;
                let gain = if elapsed < middle {
                    next.copy_from_slice(old);
                    (middle - elapsed) * 256 / middle
                } else {
                    (elapsed - middle) * 256 / (duration - middle)
                } as u16;
                for pixel in next.as_chunks_mut::<4>().0 {
                    for channel in &mut pixel[..3] {
                        *channel = ((u16::from(*channel) * gain + 128) >> 8) as u8;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clocks_endpoints_and_alpha_are_exact_for_every_effect() {
        for effect in Effect::ALL {
            let tr = Transition {
                effect,
                duration_ms: if effect == Effect::Cut { 0 } else { 800 },
            };
            assert!(tr.validate().is_ok());
            let a = [200, 0, 40, 255].repeat(8);
            let b = [0, 180, 40, 255].repeat(8);
            let mut frame = b.clone();
            tr.paint(tr.samples(), 4, &a, &mut frame);
            assert_eq!(frame, b);
            tr.paint(0, 4, &a, &mut frame);
            if effect == Effect::Cut {
                assert_eq!(frame, b);
                continue;
            }
            assert_eq!(frame, a);
            let mut frame = b.clone();
            tr.paint(19200, 4, &a, &mut frame);
            let pixels = frame.as_chunks::<4>().0;
            for (i, &p) in pixels.iter().enumerate() {
                let expected = match effect {
                    Effect::Dissolve => [100, 90, 40, 255],
                    Effect::FadeBlack => [0, 0, 0, 255],
                    Effect::WipeRight if i % 4 < 2 => [0, 180, 40, 255],
                    Effect::WipeLeft if i % 4 >= 2 => [0, 180, 40, 255],
                    _ => [200, 0, 40, 255],
                };
                assert_eq!(p, expected);
            }
        }
    }
    #[test]
    fn every_black_transition_contains_one_black_frame_including_odd_lengths() {
        for count in 3..=50 {
            let spec = Transition {
                effect: Effect::FadeBlack,
                duration_ms: count * 40,
            };
            let mut black = 0;
            for n in 0..=count {
                let mut p = [255; 4];
                spec.paint(u64::from(n) * 1920, 1, &[255; 4], &mut p);
                if p == [0, 0, 0, 255] {
                    black += 1;
                }
            }
            assert_eq!(black, 1, "{spec:?}");
        }
    }

    #[test]
    fn linear_audio_never_doubles_and_has_no_steps_at_block_boundaries() {
        let tr = Transition {
            effect: Effect::Dissolve,
            duration_ms: 800,
        };
        let mut previous = -19201;
        for i in 0..20 {
            let mut next = [19200; 1920];
            tr.mix(i * 1920, &[-19200; 1920], &mut next);
            for sample in next {
                assert_eq!(sample, previous + 1);
                previous = sample;
            }
            let mut same = [i32::MIN; 1920];
            tr.mix(i * 1920, &[i32::MIN; 1920], &mut same);
            assert_eq!(same, [i32::MIN; 1920]);
        }
        assert_eq!(previous, 19199);
        for ms in [0, 80, 125, 2040, u16::MAX] {
            assert!(
                Transition {
                    duration_ms: ms,
                    ..tr
                }
                .validate()
                .is_err()
            );
        }
    }
}

//! Portable mono DSP. All times are on the 48 kHz programme clock.
use crate::monitor_feed::RATE;
use serde::{Deserialize, Serialize};

pub const MAX_MS: u16 = 1000;
const PER_MS: usize = RATE as usize / 1000;
const WINDOW: usize = 5 * PER_MS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Effects {
    pub mic_ms: u16,
    pub system_ms: u16,
    pub media_ms: u16,
    #[serde(skip_serializing_if = "crate::scene::timing::zero")]
    pub test_video_ms: u16,
    pub presenter_ms: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mic_compressor: Option<super::Compressor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presenter_compressor: Option<super::Compressor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mic_eq: Option<super::SpeechEq>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presenter_eq: Option<super::SpeechEq>,
    pub noise_floor_db: Option<i8>,
    pub ceiling_db: Option<i8>,
}
impl Effects {
    pub fn valid(self) -> bool {
        [
            self.mic_ms,
            self.system_ms,
            self.media_ms,
            self.test_video_ms,
            self.presenter_ms,
        ]
        .iter()
        .all(|&ms| ms <= MAX_MS)
            && self
                .noise_floor_db
                .is_none_or(|db| (-65..=-25).contains(&db))
            && self.mic_eq.is_none_or(super::SpeechEq::valid)
            && self.presenter_eq.is_none_or(super::SpeechEq::valid)
            && self.mic_compressor.is_none_or(super::Compressor::valid)
            && self
                .presenter_compressor
                .is_none_or(super::Compressor::valid)
            && self.ceiling_db.is_none_or(|db| (-18..=-1).contains(&db))
    }
    pub(super) fn bypass(&self) -> bool {
        *self == Self::default()
    }
}

/// Retiming or muting invalidates all pending samples in constant time.
/// Allocate once when opening the source, outside the render loop.
pub struct Delay {
    ring: Box<[i16]>,
    length: usize,
    valid: usize,
    cursor: usize,
}
impl Default for Delay {
    fn default() -> Self {
        Self {
            ring: vec![0; usize::from(MAX_MS) * PER_MS].into_boxed_slice(),
            length: 0,
            valid: 0,
            cursor: 0,
        }
    }
}
impl Delay {
    /// Fork the pending samples at a scene handoff without allocating.
    pub fn copy_from(&mut self, source: &Self) {
        self.ring.copy_from_slice(&source.ring);
        self.length = source.length;
        self.valid = source.valid;
        self.cursor = source.cursor;
    }
    pub fn clear(&mut self) {
        self.cursor = 0;
        self.valid = 0;
    }
    pub fn apply(&mut self, ms: u16, pcm: &mut [i16]) {
        let length = usize::from(ms.min(MAX_MS)) * PER_MS;
        if self.length != length {
            self.clear();
            self.length = length;
        }
        if length == 0 {
            return;
        }
        for sample in pcm {
            let previous = std::mem::replace(&mut self.ring[self.cursor], *sample);
            *sample = if self.valid == length {
                previous
            } else {
                self.valid += 1;
                0
            };
            self.cursor += 1;
            if self.cursor == length {
                self.cursor = 0;
            }
        }
    }
}

fn amplitude(db: i8) -> f64 {
    32767. * 10_f64.powf(f64::from(db) / 20.)
}

/// 80 Hz second-order Butterworth high-pass and a downward expander.
/// Use a short block RMS so a single zero crossing cannot close the gate.
#[derive(Default)]
pub(super) struct Noise {
    z1: f64,
    z2: f64,
    gain: f64,
    hold: usize,
}
impl Noise {
    pub fn apply(&mut self, pcm: &mut [i16], db: i8) -> u8 {
        let threshold = amplitude(db);
        let k = (std::f64::consts::PI * 80. / f64::from(RATE)).tan();
        let norm = 1. / (1. + std::f64::consts::SQRT_2 * k + k * k);
        let a1 = 2. * (k * k - 1.) * norm;
        let a2 = (1. - std::f64::consts::SQRT_2 * k + k * k) * norm;
        let mut filtered = [0.; WINDOW];
        for chunk in pcm.chunks_mut(WINDOW) {
            let mut power = 0.;
            for (&sample, y) in chunk.iter().zip(&mut filtered) {
                let x = f64::from(sample) * norm;
                *y = x + self.z1;
                self.z1 = self.z2 - 2. * x - a1 * *y;
                self.z2 = x - a2 * *y;
                power += *y * *y;
            }
            let ratio = power / (chunk.len() as f64 * threshold * threshold);
            if ratio >= 1. {
                self.hold = 100 * PER_MS;
            }
            let target = if self.hold > 0 {
                1.
            } else {
                ratio.clamp(0.063, 1.)
            };
            self.hold = self.hold.saturating_sub(chunk.len());
            for (s, &y) in chunk.iter_mut().zip(&filtered) {
                let time = if target > self.gain { 2 } else { 90 };
                self.gain += (target - self.gain) / (time * PER_MS) as f64;
                *s = (y * self.gain).round() as i16;
            }
        }
        ((1. - self.gain) * 100.).round() as u8
    }
}

pub(super) struct Limiter {
    gain: f64,
}
impl Default for Limiter {
    fn default() -> Self {
        Self { gain: 1. }
    }
}
impl Limiter {
    /// Peak limiting before narrowing to i16. Look ahead within the available
    /// block and release over 160 ms. Never delay the programme by a block.
    pub fn apply(&mut self, wide: &[i32], pcm: &mut [i16], db: i8) -> u8 {
        let ceiling = amplitude(db).floor();
        let bound = |samples: &[i32]| {
            let peak = samples
                .iter()
                .map(|s| s.unsigned_abs())
                .max()
                .unwrap_or(0)
                .max(1);
            (ceiling / f64::from(peak)).min(1.)
        };
        let mut minimum = 1_f64;
        let mut chunks = wide.chunks(WINDOW).peekable();
        for dst in pcm.chunks_mut(WINDOW) {
            let src = chunks.next().unwrap();
            let cap = bound(src);
            self.gain = self.gain.min(cap);
            let target = chunks.peek().map_or(cap, |next| cap.min(bound(next)));
            let delta = ((target - self.gain) / src.len() as f64).min(1. / (160 * PER_MS) as f64);
            for (out, &x) in dst.iter_mut().zip(src) {
                self.gain = (self.gain + delta).min(cap);
                minimum = minimum.min(self.gain);
                *out = (f64::from(x) * self.gain).round() as i16;
            }
        }
        ((1. - minimum) * 100.).round() as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mix::{Levels, SceneMix};

    #[test]
    fn validate_before_applying_processing_or_delay_values() {
        let l = Levels::default();
        let valid = |effects| Levels { effects, ..l }.valid();
        assert!(valid(Effects {
            mic_ms: 1000,
            noise_floor_db: Some(-65),
            ceiling_db: Some(-1),
            ..Default::default()
        }));
        for effects in [
            Effects {
                test_video_ms: 1001,
                ..Default::default()
            },
            Effects {
                mic_ms: 1001,
                ..Default::default()
            },
            Effects {
                system_ms: u16::MAX,
                ..Default::default()
            },
            Effects {
                media_ms: 1001,
                ..Default::default()
            },
            Effects {
                presenter_ms: 1001,
                ..Default::default()
            },
            Effects {
                noise_floor_db: Some(-24),
                ..Default::default()
            },
            Effects {
                ceiling_db: Some(0),
                ..Default::default()
            },
        ] {
            assert!(!valid(effects));
        }
    }

    #[test]
    fn offsets_are_sample_exact_across_irregular_block_boundaries() {
        let mut delay = Delay::default();
        for ms in [0, 1, 17, 40, 137, 1000, 0] {
            let original: Vec<_> = (0..100321).map(|i| (i % 30000 + 1) as i16).collect();
            let mut out = original.clone();
            for chunk in out.chunks_mut(617) {
                delay.apply(ms, chunk);
            }
            let n = usize::from(ms) * 48;
            assert!(out[..n].iter().all(|&s| s == 0));
            assert_eq!(out[n..], original[..out.len() - n]);
        }
    }

    #[test]
    fn muting_disconnecting_or_retiming_never_restores_queued_microphone_samples() {
        for scenario in 0..4 {
            let mut mix = SceneMix::default();
            let mut levels = Levels::default();
            levels.effects.mic_ms = 100;
            levels.effects.system_ms = 60;
            let zero = [0; 1920];
            let mut mic = zero;
            let mut system = zero;
            mic[0] = 9000;
            system[0] = 1234;
            assert_eq!(mix.render(levels, &zero, &zero, &mic, &system).0, zero);
            match scenario {
                0 => levels.microphone.muted = true,
                1 => levels.mute_all = true,
                2 => mix.reset_mic(),
                _ => levels.effects.mic_ms = 75,
            }
            let second = mix.render(levels, &zero, &zero, &zero, &zero).0;
            assert_eq!(second[960], if scenario == 1 { 0 } else { 1234 });
            levels.mute_all = false;
            levels.microphone.muted = false;
            for _ in 0..4 {
                assert_eq!(mix.render(levels, &zero, &zero, &zero, &zero).0, zero);
            }
        }
    }

    #[test]
    fn mic_filter_attenuates_rumble_and_gaps_but_allows_clear_speech_bands() {
        fn measure(hz: f64, peak: f64) -> f64 {
            let mut mix = SceneMix::default();
            let mut levels = Levels::default();
            levels.effects.noise_floor_db = Some(-45);
            let mut ratio = 0.;
            for block in 0..24 {
                let mic: [i16; 1920] = std::array::from_fn(|i| {
                    let t = (block * 1920 + i) as f64 / 48000.;
                    (peak * (t * hz * std::f64::consts::TAU).sin()).round() as i16
                });
                let zero = [0; 1920];
                let (out, meter) = mix.render(levels, &zero, &zero, &mic, &zero);
                assert_eq!(meter.microphone, peak as u16);
                let power = |pcm: &[i16]| pcm.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>();
                ratio = (power(&out) / power(&mic)).sqrt();
            }
            20. * ratio.log10()
        }
        let rumble = measure(25., 8000.);
        let quiet = measure(1000., 45.);
        let speech = measure(1000., 8000.);
        eprintln!("synthetic mic: 25 Hz {rumble:.2} dB, gap {quiet:.2} dB, 1 kHz {speech:.3} dB");
        assert!(rumble < -19. && quiet < -20. && speech.abs() < 0.05);
    }

    #[test]
    fn limiter_keeps_a_wide_sum_below_ceiling_without_flattening_its_waveform() {
        let mut mix = SceneMix::default();
        let mut levels = Levels::default();
        levels.effects.ceiling_db = Some(-6);
        let signal: [i32; 1920] = std::array::from_fn(|i| {
            (80000. * (i as f64 * std::f64::consts::TAU / 48.).sin()).round() as i32
        });
        let zero = [0; 1920];
        let (out, meter) = mix.render_bus(levels, &signal, &zero, &zero, &zero);
        assert!(!meter.clipped && meter.limit_reduction_percent > 75);
        assert_eq!(meter.output, amplitude(-6).floor() as u16);
        assert!(out.iter().zip(signal).all(|(&y, x)| {
            (f64::from(y) - f64::from(x) * f64::from(meter.output) / 80000.).abs() <= 1.
        }));
        for _ in 0..5 {
            mix.render(levels, &zero, &zero, &zero, &zero);
        }
        let small = [4000; 1920];
        let (out, meter) = mix.render(levels, &small, &zero, &zero, &zero);
        assert_eq!(out, small);
        assert_eq!(meter.limit_reduction_percent, 0);
        for db in -18..=-1 {
            levels.effects.ceiling_db = Some(db);
            let mut wide = [0; 1920];
            for i in [0, 1, 239, 240, 1000, 1919] {
                wide[i] = if i % 2 == 0 { i32::MIN } else { i32::MAX };
            }
            let (_, meter) = mix.render_bus(levels, &wide, &zero, &zero, &zero);
            assert!(meter.output <= amplitude(db).floor() as u16);
        }
    }
}

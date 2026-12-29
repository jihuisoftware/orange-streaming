//! Feed-forward speech compression at the programme sample rate. Each bus
//! owns separate detectors for the microphone and the presenter.
use crate::monitor_feed::RATE;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

/// Times are one-pole time constants. The compressor only attenuates.
/// The existing source fader remains the post-compression gain control.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Compressor {
    pub threshold_db: i8,
    pub ratio: u8,
    pub attack_ms: u16,
    pub release_ms: u16,
}

impl Default for Compressor {
    fn default() -> Self {
        Self {
            threshold_db: -18,
            ratio: 3,
            attack_ms: 10,
            release_ms: 180,
        }
    }
}
impl Compressor {
    pub const THRESHOLD: std::ops::RangeInclusive<i8> = -40..=-3;
    pub const RATIO: std::ops::RangeInclusive<u8> = 2..=10;
    pub const ATTACK: std::ops::RangeInclusive<u16> = 1..=100;
    pub const RELEASE: std::ops::RangeInclusive<u16> = 40..=1200;

    pub fn valid(self) -> bool {
        Self::THRESHOLD.contains(&self.threshold_db)
            && Self::RATIO.contains(&self.ratio)
            && Self::ATTACK.contains(&self.attack_ms)
            && Self::RELEASE.contains(&self.release_ms)
    }

    fn target(self, peak: u16) -> f64 {
        if peak == 0 {
            return 1.;
        }
        let above = 20. * (f64::from(peak) / 32768.).log10() - f64::from(self.threshold_db);
        // A 6 dB soft knee joins the unity slope to the selected ratio.
        let over = if above <= -3. {
            return 1.;
        } else if above < 3. {
            (above + 3.).powi(2) / 12.
        } else {
            above
        };
        let reduction = over * (1. - 1. / f64::from(self.ratio));
        10_f64.powf(-reduction / 20.)
    }
}

const MS: usize = RATE as usize / 1000;

pub(super) struct Envelope {
    peaks: [u16; 10],
    cursor: usize,
    samples: usize,
    peak: u16,
    gain: f64,
    target: f64,
    enabled: bool,
}
impl Default for Envelope {
    fn default() -> Self {
        Self {
            peaks: [0; 10],
            cursor: 0,
            samples: 0,
            peak: 0,
            gain: 1.,
            target: 1.,
            enabled: false,
        }
    }
}
impl Envelope {
    /// No lookahead and no PCM history. The detector follows completed
    /// milliseconds across arbitrary block boundaries, including 30 fps.
    /// Return the largest applied reduction in tenths of a dB.
    pub(super) fn apply(&mut self, settings: Option<Compressor>, pcm: &mut [i16]) -> u16 {
        let Some(settings) = settings.filter(|c| c.valid()) else {
            if self.enabled {
                *self = Self::default();
            }
            return 0;
        };
        self.enabled = true;
        let coefficient = |ms: u16| 1. - (-1. / (f64::from(ms) * MS as f64)).exp();
        let attack = coefficient(settings.attack_ms);
        let release = coefficient(settings.release_ms);
        let mut lowest = 1.0_f64;
        for sample in pcm {
            self.peak = self.peak.max(sample.unsigned_abs());
            self.samples += 1;
            if self.samples == MS {
                self.peaks[self.cursor] = self.peak;
                self.cursor = (self.cursor + 1) % self.peaks.len();
                self.peak = 0;
                self.samples = 0;
                self.target = settings.target(*self.peaks.iter().max().unwrap());
            }
            let speed = if self.target < self.gain {
                attack
            } else {
                release
            };
            self.gain += (self.target - self.gain) * speed;
            lowest = lowest.min(self.gain);
            *sample = (f64::from(*sample) * self.gain).round() as i16;
        }
        (-200. * lowest.log10()).round() as u16
    }
}

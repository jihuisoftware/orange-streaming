//! Speech detection and gain ramps run on each output's own 48 kHz timeline.
use crate::monitor_feed::RATE;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

const SAMPLES_PER_MS: u32 = RATE / 1000;
const WINDOW: u32 = 10 * SAMPLES_PER_MS;
const PERCENT: i64 = 256;
const UNITY: i64 = 100 * PERCENT;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DuckTrigger {
    Microphone,
    Presenter,
    Either,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DuckTarget {
    Media,
    System,
    Both,
}

/// An optional tuning for the original duck_background switch. A complete
/// tuning is required so an older or incomplete client cannot add a source.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Ducking {
    pub trigger: DuckTrigger,
    pub target: DuckTarget,
    pub threshold_db: i8,
    pub floor_percent: u8,
    pub attack_ms: u16,
    pub hold_ms: u16,
    pub release_ms: u16,
}

impl Default for Ducking {
    fn default() -> Self {
        Self {
            trigger: DuckTrigger::Either,
            target: DuckTarget::Media,
            threshold_db: -36,
            floor_percent: 25,
            attack_ms: 40,
            hold_ms: 240,
            release_ms: 400,
        }
    }
}

impl Ducking {
    pub const THRESHOLD: std::ops::RangeInclusive<i8> = -60..=-6;
    pub const FLOOR: std::ops::RangeInclusive<u8> = 0..=95;
    pub const ATTACK: std::ops::RangeInclusive<u16> = 5..=500;
    pub const HOLD: std::ops::RangeInclusive<u16> = 10..=2000;
    pub const RELEASE: std::ops::RangeInclusive<u16> = 20..=3000;

    pub fn valid(self) -> bool {
        Self::THRESHOLD.contains(&self.threshold_db)
            && Self::FLOOR.contains(&self.floor_percent)
            && Self::ATTACK.contains(&self.attack_ms)
            && Self::HOLD.contains(&self.hold_ms)
            && Self::RELEASE.contains(&self.release_ms)
    }
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    fn energy(self) -> i64 {
        // Keep the original 512 PCM threshold (about -36.12 dBFS) exactly.
        let amplitude = if self.threshold_db == -36 {
            512
        } else {
            (32768. * 10f64.powf(f64::from(self.threshold_db) / 20.)).round() as i64
        };
        i64::from(WINDOW) * amplitude * amplitude
    }
}

#[derive(Default)]
struct Ramp {
    value: i64,
    start: i64,
    goal: i64,
    length: i64,
    left: i64,
}
impl Ramp {
    // Evaluate from the start point. Even a five-point change spread over
    // three seconds reaches its exact destination, independent of block size.
    fn advance(&mut self, goal: i64, settings: Ducking) -> i64 {
        if self.goal != goal {
            self.start = self.value;
            self.goal = goal;
            let ms = if goal > self.value {
                settings.attack_ms
            } else {
                settings.release_ms
            };
            self.length = i64::from(ms) * i64::from(SAMPLES_PER_MS);
            self.left = self.length;
        }
        if self.left > 0 {
            self.left -= 1;
            self.value = self.goal + (self.start - self.goal) * self.left / self.length;
        }
        UNITY - self.value
    }
    fn percent(&self) -> u8 {
        ((self.value + PERCENT / 2) / PERCENT) as u8
    }
}

#[derive(Default)]
pub(super) struct Duck {
    tuning: Option<Ducking>,
    threshold: i64,
    peak_energy: i64,
    triggers: [bool; 2],
    samples: u32,
    energy: [i64; 2],
    hold: u32,
    media: Ramp,
    system: Ramp,
}

impl Duck {
    pub(super) const UNITY: i64 = UNITY;
    pub(super) fn clear_mic(&mut self) {
        // A device reset must not cut the detector window of the presenter.
        self.energy[1] = 0;
    }
    fn clear_window(&mut self) {
        self.energy = [0; 2];
        self.samples = 0;
    }
    pub(super) fn begin(&mut self, levels: super::Levels) -> bool {
        self.peak_energy = 0;
        if levels.mute_all {
            *self = Self::default();
            return false;
        }
        if !levels.duck_background {
            self.clear_window();
            self.hold = 0;
            self.triggers = [false; 2];
            // Disabling a running effect fades both beds back to unity.
            return self.media.value != 0 || self.system.value != 0;
        }
        let settings = levels.ducking;
        let triggers = [
            settings.trigger != DuckTrigger::Microphone && levels.presenter.gain() > 0,
            settings.trigger != DuckTrigger::Presenter && levels.microphone.gain() > 0,
        ];
        if self.tuning != Some(settings) {
            if self.tuning.is_none_or(|s| {
                settings.trigger != s.trigger || settings.threshold_db != s.threshold_db
            }) {
                self.clear_window();
                self.hold = 0;
                self.threshold = settings.energy();
            }
            self.hold = self.hold.min(u32::from(settings.hold_ms) * SAMPLES_PER_MS);
            self.tuning = Some(settings);
        }
        if self.triggers != triggers {
            self.clear_window();
            self.triggers = triggers;
        }
        true
    }

    pub(super) fn gains(&mut self, presenter: i64, mic: i64) -> [i64; 2] {
        let settings = self.tuning.unwrap_or_default();
        // Separate RMS windows avoid cancellation between opposite phases.
        if self.triggers[0] {
            self.energy[0] += presenter * presenter;
        }
        if self.triggers[1] {
            self.energy[1] += mic * mic;
        }
        self.samples += 1;
        if self.samples == WINDOW {
            let peak = self.energy[0].max(self.energy[1]);
            self.peak_energy = self.peak_energy.max(peak);
            if peak >= self.threshold {
                self.hold = u32::from(settings.hold_ms) * SAMPLES_PER_MS;
            }
            self.clear_window();
        }
        let reduction = if self.hold > 0 {
            self.hold -= 1;
            (100 - i64::from(settings.floor_percent)) * PERCENT
        } else {
            0
        };
        let media = if settings.target == DuckTarget::System {
            0
        } else {
            reduction
        };
        let system = if settings.target == DuckTarget::Media {
            0
        } else {
            reduction
        };
        [
            self.media.advance(media, settings),
            self.system.advance(system, settings),
        ]
    }
    pub(super) fn rms(&self) -> u16 {
        (self.peak_energy / i64::from(WINDOW))
            .isqrt()
            .min(i64::from(u16::MAX)) as u16
    }
    pub(super) fn reductions(&self) -> [u8; 2] {
        [self.media.percent(), self.system.percent()]
    }
}

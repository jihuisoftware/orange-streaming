//! Three peaking filters per voice and per destination bus. Process after
//! compression, in wide precision until the output limiter or final clamp.
use crate::monitor_feed::RATE;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeechEq {
    pub low_db: i8,
    pub mid_db: i8,
    pub high_db: i8,
}

impl SpeechEq {
    pub const GAIN: std::ops::RangeInclusive<i8> = -9..=9;
    pub const HZ: [u16; 3] = [160, 1600, 6400];

    fn gains(self) -> [i8; 3] {
        [self.low_db, self.mid_db, self.high_db]
    }

    pub fn valid(self) -> bool {
        self.gains().iter().all(|g| Self::GAIN.contains(g))
    }
}

#[derive(Default)]
struct Bell {
    b0: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Bell {
    // Bilinear peaking EQ, Q = 0.9. The normalized b1 and a1 coincide.
    fn new(hz: u16, db: i8) -> Self {
        let w = std::f64::consts::TAU * f64::from(hz) / f64::from(RATE);
        let alpha = w.sin() / (2. * 0.9);
        let a = 10_f64.powf(f64::from(db) / 40.);
        let norm = (1. + alpha / a).recip();
        Self {
            b0: (1. + alpha * a) * norm,
            b2: (1. - alpha * a) * norm,
            a1: -2. * w.cos() * norm,
            a2: (1. - alpha / a) * norm,
            ..Self::default()
        }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.z2 + self.a1 * (x - y);
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

#[derive(Default)]
struct Chain {
    tuning: SpeechEq,
    bands: [Bell; 3],
    count: usize,
}

impl Chain {
    fn new(tuning: SpeechEq) -> Self {
        let mut chain = Self {
            tuning,
            ..Self::default()
        };
        for (hz, db) in SpeechEq::HZ.into_iter().zip(tuning.gains()) {
            if db != 0 {
                chain.bands[chain.count] = Bell::new(hz, db);
                chain.count += 1;
            }
        }
        chain
    }

    #[inline]
    fn process(&mut self, mut x: f64) -> f64 {
        for band in &mut self.bands[..self.count] {
            x = band.process(x);
        }
        x
    }
}

const FADE: u16 = (RATE / 200) as u16;

#[derive(Default)]
pub(super) struct Tone {
    current: Chain,
    previous: Chain,
    remaining: u16,
}

impl Tone {
    pub fn active(&self) -> bool {
        self.current.count != 0 || self.remaining != 0
    }

    // Live edits arrive at programme frame boundaries, more than 5 ms
    // apart. Blend complete stable chains instead of moving their poles.
    pub fn configure(&mut self, tuning: Option<SpeechEq>) {
        let tuning = tuning.filter(|eq| eq.valid()).unwrap_or_default();
        if tuning != self.current.tuning {
            self.previous = std::mem::replace(&mut self.current, Chain::new(tuning));
            self.remaining = FADE;
        } else {
            for band in &mut self.current.bands[..self.current.count] {
                if band.z1.abs().max(band.z2.abs()) < 1e-20 {
                    band.z1 = 0.;
                    band.z2 = 0.;
                }
            }
        }
    }

    #[inline]
    pub fn process(&mut self, sample: i16) -> i64 {
        if !self.active() {
            return i64::from(sample);
        }
        let x = f64::from(sample);
        let mut y = self.current.process(x);
        if self.remaining > 0 {
            let old = self.previous.process(x);
            y += (old - y) * f64::from(self.remaining) / f64::from(FADE);
            self.remaining -= 1;
        }
        y.round() as i64
    }
}

#[cfg(test)]
mod tests;

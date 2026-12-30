//! Mono mix loudness on the 48 kHz sample clock. See ITU-R BS.1770-5,
//! Annex 1 (Tables 1 and 2) and EBU Tech 3341. No PCM is retained.
use crate::monitor_feed::RATE;
use serde::{Deserialize, Serialize};

const STEP: usize = RATE as usize / 10;
const _: () = assert!(RATE == 48_000);
const BINS: usize = 8_001; // -70 .. +10 LUFS, 0.01 LU steps

/// Values are tenths of a LUFS. A complete but silent window has no value.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reading {
    pub tenths: u64,
    pub momentary: Option<i16>,
    pub short: Option<i16>,
    pub integrated: Option<i16>,
    pub max_short: Option<i16>,
}

impl Reading {
    fn valid(self) -> bool {
        [self.momentary, self.short, self.integrated, self.max_short]
            .into_iter()
            .flatten()
            .all(|n| (-1200..=100).contains(&n))
            && self.integrated.is_none_or(|v| v >= -700)
            && self.short <= self.max_short
            && (self.tenths >= 4 || (self.momentary.is_none() && self.integrated.is_none()))
            && (self.tenths >= 30 || self.max_short.is_none())
    }

    pub fn display(self, value: Option<i16>, minimum: u64) -> String {
        match value {
            Some(n) => format!("{:.1}", f64::from(n) / 10.),
            None if self.tenths < minimum => "测量中".into(),
            None => "—".into(),
        }
    }
}

/// One checkpoint per minute and one at mixer shutdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub finished: bool,
    pub stream: Reading,
    pub recording: Reading,
    pub monitor: Reading,
}
impl Report {
    pub fn valid(self) -> bool {
        self.stream.tenths >= 4
            && [self.stream, self.recording, self.monitor]
                .into_iter()
                .all(|r| r.valid() && r.tenths == self.stream.tenths)
    }
    pub fn description(self) -> String {
        let phase = if self.finished {
            "结束"
        } else {
            "分钟汇总"
        };
        let mut text = format!(
            "混音响度 · {phase} · {:.1} 秒 · 累计 / 最高短时 (LUFS)",
            self.stream.tenths as f64 / 10.
        );
        for (name, r) in [
            ("推流", self.stream),
            ("录制", self.recording),
            ("监听", self.monitor),
        ] {
            text.push_str(&format!(
                "\n{name}  {} / {}",
                r.display(r.integrated, 4),
                r.display(r.max_short, 30)
            ));
        }
        text
    }
}

#[derive(Default)]
struct Filter {
    z1: f64,
    z2: f64,
}

impl Filter {
    #[inline]
    fn run(&mut self, x: f64, b: [f64; 3], a: [f64; 2]) -> f64 {
        let y = b[0] * x + self.z1;
        self.z1 = b[1] * x - a[0] * y + self.z2;
        self.z2 = b[2] * x - a[1] * y;
        y
    }

    fn flush_tiny(&mut self) {
        // Prevent subnormal filter tails during extended silence.
        if self.z1.abs() < 1e-24 && self.z2.abs() < 1e-24 {
            *self = Self::default();
        }
    }
}

fn lufs(power: f64) -> f64 {
    -0.691 + 10. * power.log10()
}

fn level(power: f64) -> Option<i16> {
    (power > 1e-12).then(|| (lufs(power) * 10.).round().max(-1200.) as i16)
}

#[derive(Default, Clone, Copy)]
struct Sum {
    count: u64,
    power: f64,
}
impl Sum {
    fn mean(self) -> f64 {
        self.power / self.count as f64
    }
}

struct Gate {
    absolute: Sum,
    bins: Box<[Sum]>,
}
impl Default for Gate {
    fn default() -> Self {
        Self {
            absolute: Sum::default(),
            bins: vec![Sum::default(); BINS].into_boxed_slice(),
        }
    }
}
impl Gate {
    fn add(&mut self, power: f64) -> Option<i16> {
        let value = lufs(power);
        if value <= -70. {
            return None;
        }
        let index = (((value + 70.) * 100.) as usize).min(BINS - 1);
        for bin in [&mut self.absolute, &mut self.bins[index]] {
            bin.count += 1;
            bin.power += power;
        }
        // Re-evaluate the relative gate over the whole show. Energy is
        // unrounded. Only a bin straddling the gate uses its average.
        let threshold = self.absolute.mean() / 10.;
        let mut kept = Sum::default();
        for bin in self.bins.iter() {
            if bin.power > threshold * bin.count as f64 {
                kept.count += bin.count;
                kept.power += bin.power;
            }
        }
        level(kept.mean())
    }
}

#[derive(Default)]
pub(super) struct Analyzer {
    shelf: Filter,
    high_pass: Filter,
    gate: Gate,
    cursor: usize,
    energy: [f64; 30],
    samples: usize,
    pending: f64,
    reading: Reading,
}

impl Analyzer {
    pub(super) fn push(&mut self, pcm: &[i16]) -> Reading {
        for &sample in pcm {
            let x = self.shelf.run(
                f64::from(sample) / 32768.,
                [1.53512485958697, -2.69169618940638, 1.19839281085285],
                [-1.69065929318241, 0.73248077421585],
            );
            let y = self
                .high_pass
                .run(x, [1., -2., 1.], [-1.99004745483398, 0.99007225036621]);
            self.pending += y * y;
            self.samples += 1;
            if self.samples == STEP {
                self.finish_step();
            }
        }
        self.reading
    }

    fn finish_step(&mut self) {
        self.shelf.flush_tiny();
        self.high_pass.flush_tiny();
        self.energy[self.cursor] = std::mem::take(&mut self.pending) / STEP as f64;
        self.samples = 0;
        self.cursor = (self.cursor + 1) % self.energy.len();
        let r = &mut self.reading;
        r.tenths += 1;
        if r.tenths >= 4 {
            let power = (1..=4)
                .map(|i| self.energy[(self.cursor + 30 - i) % 30])
                .sum::<f64>()
                / 4.;
            r.momentary = level(power);
            if let Some(value) = self.gate.add(power) {
                r.integrated = Some(value);
            }
        }
        if r.tenths >= 30 {
            r.short = level(self.energy.iter().sum::<f64>() / 30.);
            r.max_short = r.max_short.max(r.short);
        }
    }
}

#[cfg(test)]
mod tests;

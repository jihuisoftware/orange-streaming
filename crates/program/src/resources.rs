//! Per-media-worker process measurements. These counters never enter billing.
//! Attribute each interval to the minute containing its last millisecond.
use serde::{Deserialize, Serialize};
mod graphics;
pub use graphics::{Graphics, GraphicsMinute};
/// Opt-in for clients able to read the extended process-minute and CSV
/// formats. Older clients reject unknown resource fields.
pub const GRAPHICS_HEADER: &str = "x-orange-gpu-segments";

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Minute {
    pub minute: u64,
    pub elapsed_ms: u64,
    pub observed_at_ms: u64,
    pub samples: u32,
    pub missing: u32,
    pub longest_gap_ms: u64,
    pub measured_ms: u64,
    pub cpu_us: u64,
    pub rss_bytes: Option<u64>,
    pub peak_rss_bytes: Option<u64>,
    pub dedicated_bytes: Option<u64>,
    pub peak_dedicated_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphics: Option<GraphicsMinute>,
}

impl Minute {
    pub fn valid(&self) -> bool {
        self.minute == self.elapsed_ms.saturating_sub(1) / 60_000
            && self.elapsed_ms <= i64::MAX as u64
            && self.observed_at_ms > 0
            && self.samples.saturating_add(self.missing) > 0
            && self.measured_ms <= self.elapsed_ms
            && (self.measured_ms > 0 || self.cpu_us == 0)
            && self.longest_gap_ms <= self.elapsed_ms
            && (self.samples == 0) == self.peak_rss_bytes.is_none()
            && self.rss_bytes <= self.peak_rss_bytes
            && self.dedicated_bytes <= self.peak_dedicated_bytes
            && self
                .graphics
                .is_none_or(|g| g.valid(u64::from(self.samples) + u64::from(self.missing)))
    }
    pub fn fresh(&self, now_ms: u64) -> bool {
        self.valid()
            && now_ms
                .checked_sub(self.observed_at_ms)
                .is_some_and(|age| age <= 15_000)
    }
    /// CPU usage in single logical CPU equivalents. Two busy cores are 200%.
    pub fn cpu_percent(&self) -> Option<f64> {
        (self.measured_ms > 0).then(|| self.cpu_us as f64 / (10. * self.measured_ms as f64))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Reading {
    pub cpu_us: u64,
    pub rss_bytes: u64,
}

#[derive(Default)]
pub struct Accumulator {
    current: Minute,
    previous: Option<(u64, Option<Reading>)>,
}

impl Accumulator {
    pub fn push(
        &mut self,
        elapsed_ms: u64,
        observed_at_ms: u64,
        reading: Option<Reading>,
        dedicated_bytes: Option<u64>,
    ) -> Option<Minute> {
        self.with_graphics(elapsed_ms, observed_at_ms, reading, dedicated_bytes, None)
    }
    pub fn with_graphics(
        &mut self,
        elapsed_ms: u64,
        observed_at_ms: u64,
        reading: Option<Reading>,
        dedicated_bytes: Option<u64>,
        graphics: Option<Graphics>,
    ) -> Option<Minute> {
        if self.previous.is_some_and(|(at, _)| elapsed_ms <= at) {
            return None;
        }
        let minute = elapsed_ms.saturating_sub(1) / 60_000;
        if self.current.minute != minute {
            self.current = Minute {
                minute,
                ..Default::default()
            };
        }
        let row = &mut self.current;
        row.elapsed_ms = elapsed_ms;
        row.observed_at_ms = observed_at_ms;
        if let Some((last, previous)) = self.previous.replace((elapsed_ms, reading)) {
            let gap = elapsed_ms - last;
            row.longest_gap_ms = row.longest_gap_ms.max(gap);
            if let (Some(new), Some(old)) = (reading, previous)
                && let Some(delta) = new.cpu_us.checked_sub(old.cpu_us)
            {
                row.measured_ms += gap;
                row.cpu_us = row.cpu_us.saturating_add(delta);
            }
        }
        if reading.is_some() {
            row.samples += 1;
        } else {
            row.missing += 1;
        }
        row.rss_bytes = reading.map(|r| r.rss_bytes);
        row.peak_rss_bytes = row.peak_rss_bytes.max(row.rss_bytes);
        row.dedicated_bytes = dedicated_bytes;
        row.peak_dedicated_bytes = row.peak_dedicated_bytes.max(dedicated_bytes);
        GraphicsMinute::update(&mut row.graphics, graphics);
        Some(*row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(cpu_us: u64, rss_bytes: u64) -> Option<Reading> {
        Some(Reading { cpu_us, rss_bytes })
    }

    #[test]
    fn elapsed_clock_handles_partial_minutes_multicore_and_missing_counters() {
        let mut a = Accumulator::default();
        let first = a.push(0, 1, sample(50, 20), None).unwrap();
        assert!(first.valid() && first.cpu_percent().is_none());
        let busy = a
            .push(5000, 5001, sample(10_000_050, 50), Some(64))
            .unwrap();
        assert_eq!(busy.cpu_percent(), Some(200.));
        assert!(a.push(5000, 5002, None, None).is_none());
        let gone = a.push(10000, 10001, None, None).unwrap();
        assert_eq!(
            (gone.missing, gone.rss_bytes, gone.peak_rss_bytes),
            (1, None, Some(50))
        );
        assert_eq!(
            (gone.dedicated_bytes, gone.peak_dedicated_bytes),
            (None, Some(64))
        );
        let restored = a.push(60_000, 60_001, sample(500, 40), Some(0)).unwrap();
        assert_eq!(
            (
                restored.minute,
                restored.measured_ms,
                restored.longest_gap_ms
            ),
            (0, 5000, 50_000)
        );
        let next = a.push(62_000, 62001, sample(1_000_500, 10), None).unwrap();
        assert_eq!(
            (next.minute, next.measured_ms, next.cpu_percent()),
            (1, 2000, Some(50.))
        );
        assert_eq!(
            (next.peak_rss_bytes, next.peak_dedicated_bytes),
            (Some(10), None)
        );
        assert!(next.valid() && next.fresh(77001) && !next.fresh(77002) && !next.fresh(62000));
    }
}

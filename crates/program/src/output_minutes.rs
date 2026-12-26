//! Team publishing diagnostics. These are independent of billable usage.
//! Positions follow the frozen route order, including destinations with no traffic.
use serde::{Deserialize, Serialize};
pub mod audit;
pub mod queue;
pub mod video;

pub const PERIOD: u64 = 60_000;
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lane {
    pub id: String,
    pub bytes: u64,
    pub frames: u64,
    pub target_fps: u32,
    pub first_video_ms: Option<u64>,
    pub last_video_ms: Option<u64>,
    pub max_video_gap_ms: Option<u64>,
    pub retries: u64,
    pub skipped_frames: u64,
    pub lagged_packets: u64,
    pub queue_reads: u64,
    pub queue_sum: u64,
    pub queue_peak: u64,
    pub max_age_ms: u64,
}
impl Lane {
    pub fn send_fps(&self) -> Option<f64> {
        let span = self.last_video_ms?.checked_sub(self.first_video_ms?)?;
        (span > 0 && self.frames >= 2).then(|| (self.frames - 1) as f64 * 1000. / span as f64)
    }
    pub fn mean_queue(&self) -> Option<f64> {
        (self.queue_reads > 0).then(|| self.queue_sum as f64 / self.queue_reads as f64)
    }
    fn valid(&self, duration: u64) -> bool {
        let timing = match (
            self.frames,
            self.first_video_ms,
            self.last_video_ms,
            self.max_video_gap_ms,
        ) {
            (0, None, None, None) => true,
            (1, Some(a), Some(b), None) => a == b && b <= duration,
            (n, Some(a), Some(b), Some(gap)) if n >= 2 && a <= b && b <= duration => {
                gap <= b - a && gap.saturating_mul(n - 1) >= b - a
            }
            _ => false,
        };
        (1..=64).contains(&self.id.len())
            && timing
            && matches!(self.target_fps, 25 | 30)
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            && self.frames <= self.bytes
            && self.queue_sum >= self.queue_peak
            && self.queue_sum <= self.queue_reads.saturating_mul(self.queue_peak)
            && (self.queue_reads > 0 || self.max_age_ms == 0)
            && [
                self.bytes,
                self.retries,
                self.skipped_frames,
                self.lagged_packets,
                self.queue_reads,
                self.queue_sum,
                self.max_age_ms,
            ]
            .into_iter()
            .all(|n| n <= i64::MAX as u64)
    }
    fn advances(&self, prior: &Self) -> bool {
        self.id == prior.id
            && self.target_fps == prior.target_fps
            && prior
                .first_video_ms
                .is_none_or(|first| Some(first) == self.first_video_ms)
            && self.last_video_ms >= prior.last_video_ms
            && self.max_video_gap_ms >= prior.max_video_gap_ms
            && self.bytes >= prior.bytes
            && self.frames >= prior.frames
            && self.retries >= prior.retries
            && self.skipped_frames >= prior.skipped_frames
            && self.lagged_packets >= prior.lagged_packets
            && self.queue_reads >= prior.queue_reads
            && self.queue_sum >= prior.queue_sum
            && self.queue_peak >= prior.queue_peak
            && self.max_age_ms >= prior.max_age_ms
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Minute {
    pub minute: u64,
    pub duration_ms: u64,
    pub closed: bool,
    pub lanes: Vec<Lane>,
}
impl Minute {
    fn valid(&self, ids: &[String]) -> bool {
        self.minute <= (i64::MAX as u64 / PERIOD)
            && self.duration_ms <= PERIOD
            && (1..=16).contains(&ids.len())
            && self.lanes.len() == ids.len()
            && self
                .lanes
                .iter()
                .zip(ids)
                .all(|(l, id)| &l.id == id && l.valid(self.duration_ms))
    }
    fn advances(&self, old: &Self) -> bool {
        if old.closed {
            return old == self;
        }
        self.duration_ms >= old.duration_ms
            && self
                .lanes
                .iter()
                .zip(&old.lanes)
                .all(|(l, p)| l.advances(p))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub current: Minute,
    pub previous: Option<Minute>,
    pub observed_at_ms: u64,
}

impl Report {
    pub fn valid_after(&self, ids: &[String], last: Option<&Self>) -> bool {
        if self.observed_at_ms == 0
            || self.observed_at_ms > i64::MAX as u64
            || !self.current.valid(ids)
        {
            return false;
        }
        if let Some(prev) = &self.previous
            && (!prev.valid(ids)
                || !prev.closed
                || prev.duration_ms != PERIOD
                || prev.minute >= self.current.minute)
        {
            return false;
        }
        let Some(old) = last else { return true };
        if old.current.closed {
            return old == self;
        }
        if self.current.minute == old.current.minute {
            return self.previous == old.previous && self.current.advances(&old.current);
        }
        self.current.minute > old.current.minute
            && self.previous.as_ref().is_some_and(|p| {
                p.minute > old.current.minute
                    || (p.minute == old.current.minute && p.advances(&old.current))
            })
    }
    pub fn fresh(&self, now: u64) -> bool {
        now.checked_sub(self.observed_at_ms)
            .is_some_and(|age| age <= 15_000)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Summary {
    #[serde(default)]
    pub longest_queue_rise: Option<queue::Rise>,
    #[serde(skip)]
    queues: queue::Tracker,
    #[serde(default)]
    pub video: Vec<video::Video>,
    pub minutes: i64,
    pub missing: i64,
    pub open: i64,
    pub skipped: i64,
    pub lagged: i64,
    pub retries: i64,
    pub peak: Option<i64>,
    pub oldest_ms: Option<i64>,
    pub max_video_gap_ms: Option<i64>,
    pub min_send_fps: Option<f64>,
}

impl Summary {
    /// Rows for one execution, in ascending minute order. Sum per-lane
    /// counters but count the minute itself only once.
    pub fn append(&mut self, generation: u64, m: &Minute, timeline: &mut video::Timeline) {
        timeline.push(generation, m);
        self.video.clear();
        self.video.extend_from_slice(timeline.lanes());
        self.minutes += 1;
        self.missing = (m.minute as i64 + 1).saturating_sub(self.minutes);
        self.open += i64::from(!m.closed);
        for (slot, (l, video)) in m.lanes.iter().zip(&self.video).enumerate() {
            // PostgreSQL exports round numeric means to three decimals.
            // Match that rounding exactly, including positive half-ties.
            let mean = if m.closed && m.duration_ms == PERIOD && l.queue_reads > 0 {
                let n = u128::from(l.queue_reads);
                Some(((u128::from(l.queue_sum) * 1000 + n / 2) / n) as f64 / 1000.)
            } else {
                None
            };
            self.queues.record(generation, slot, m.minute, mean);
            self.longest_queue_rise = self.queues.best;
            self.skipped = self.skipped.saturating_add(l.skipped_frames as i64);
            self.lagged = self.lagged.saturating_add(l.lagged_packets as i64);
            self.retries = self.retries.saturating_add(l.retries as i64);
            if l.queue_reads > 0 {
                self.peak = self.peak.max(Some(l.queue_peak as i64));
                self.oldest_ms = self.oldest_ms.max(Some(l.max_age_ms as i64));
            }
            self.max_video_gap_ms = self
                .max_video_gap_ms
                .max(video.max_gap_ms.and_then(|v| i64::try_from(v).ok()));
            if let (Some(fps), Some(first), Some(last)) =
                (l.send_fps(), l.first_video_ms, l.last_video_ms)
                && last - first >= 5000
            {
                self.min_send_fps = Some(self.min_send_fps.map_or(fps, |p| p.min(fps)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_respects_export_precision_and_ignores_unsealed_tails() {
        let mut stats = Summary::default();
        let mut timeline = video::Timeline::default();
        for (i, n) in [0, 1, 2, 4, 6, 8].into_iter().enumerate() {
            let m = Minute {
                minute: i as u64,
                duration_ms: PERIOD,
                closed: i < 5,
                lanes: vec![Lane {
                    id: "slot".into(),
                    queue_reads: 2000,
                    queue_sum: n,
                    queue_peak: u64::from(n > 0),
                    target_fps: 25,
                    ..Default::default()
                }],
            };
            stats.append(7, &m, &mut timeline);
        }
        let rise = stats.longest_queue_rise.unwrap();
        assert_eq!((rise.first_minute, rise.last_minute), (2, 4));
        assert_eq!((rise.initial_mean, rise.final_mean), (0.001, 0.003));
    }
    fn sample() -> Report {
        Report {
            observed_at_ms: 1234,
            current: Minute {
                minute: 0,
                duration_ms: 1200,
                closed: false,
                lanes: vec![Lane {
                    id: "main".into(),
                    frames: 4,
                    target_fps: 25,
                    first_video_ms: Some(30),
                    last_video_ms: Some(150),
                    max_video_gap_ms: Some(40),
                    bytes: 3200,
                    queue_reads: 8,
                    queue_sum: 8,
                    queue_peak: 5,
                    max_age_ms: 42,
                    ..Default::default()
                }],
            },
            previous: None,
        }
    }
    #[test]
    fn validates_target_order_closed_rows_and_cumulative_measurements() {
        let ids = ["main".into()];
        let s = sample();
        assert!(s.valid_after(&ids, None) && s.valid_after(&ids, Some(&s)));
        assert!(s.fresh(16234) && !s.fresh(16235) && !s.fresh(1));
        assert!(!s.valid_after(&["other".into()], None));
        let mut next = s.clone();
        next.current.lanes[0].bytes -= 1;
        assert!(!next.valid_after(&ids, Some(&s)));
        next.current.lanes[0].queue_reads = 0;
        assert!(!next.valid_after(&ids, None));
        let mut next = s.clone();
        next.current.minute = 1;
        assert!(!next.valid_after(&ids, Some(&s)));
        let mut previous = s.current.clone();
        previous.closed = true;
        previous.duration_ms = PERIOD;
        next.previous = Some(previous);
        assert!(next.valid_after(&ids, Some(&s)));
        let mut forged = next.clone();
        forged.previous.as_mut().unwrap().lanes[0].bytes += 1;
        assert!(!forged.valid_after(&ids, Some(&next)));
        next.current.closed = true;
        assert!(!s.valid_after(&ids, Some(&next)));
        let mut raw = serde_json::json!(s);
        raw["current"]["lanes"][0]["private"] = true.into();
        assert!(serde_json::from_value::<Report>(raw).is_err());
    }
}

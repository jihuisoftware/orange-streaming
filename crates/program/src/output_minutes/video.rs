//! Per-destination video progress on the worker's monotonic timebase.
//! The next minute is adjacent only after a fully observed, sealed minute.
//! A resource-only row, missing minute or new generation breaks the chain.
use super::{Minute, PERIOD, Report};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gap {
    pub generation: u64,
    pub destination: u64,
    pub from_ms: u64,
    pub to_ms: u64,
    pub duration_ms: u64,
}

#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Video {
    pub destination: u64,
    pub last_frame_ms: Option<u64>,
    pub quiet_ms: u64,
    pub max_gap_ms: Option<u64>,
    pub longest_boundary: Option<Gap>,
}

#[derive(Default, Clone)]
pub struct Timeline {
    generation: Option<u64>,
    origin: u64,
    duration: u64,
    next: Option<u64>,
    lanes: Vec<Video>,
}

impl Timeline {
    pub fn lanes(&self) -> &[Video] {
        &self.lanes
    }
    pub fn push(&mut self, generation: u64, m: &Minute) {
        self.begin(generation, m.minute, m.lanes.len(), m.duration_ms, m.closed);
        for (slot, lane) in m.lanes.iter().enumerate() {
            self.observe(
                slot,
                lane.first_video_ms,
                lane.last_video_ms,
                lane.max_video_gap_ms,
            );
        }
    }

    pub(super) fn begin(
        &mut self,
        generation: u64,
        minute: u64,
        count: usize,
        duration: u64,
        closed: bool,
    ) {
        if self.generation != Some(generation) || self.lanes.len() != count {
            self.lanes = (1..=count)
                .map(|slot| Video {
                    destination: slot as u64,
                    ..Video::default()
                })
                .collect();
            self.next = None;
            self.generation = Some(generation);
        }
        for target in &mut self.lanes {
            if self.next != Some(minute) {
                target.last_frame_ms = None;
                target.quiet_ms = 0;
            }
            target.quiet_ms = target.quiet_ms.saturating_add(duration);
        }
        self.origin = minute.saturating_mul(PERIOD);
        self.duration = duration;
        self.next = if closed && duration == PERIOD {
            minute.checked_add(1)
        } else {
            None
        };
    }

    pub(super) fn observe(
        &mut self,
        index: usize,
        first: Option<u64>,
        last: Option<u64>,
        inside: Option<u64>,
    ) {
        let slot = &mut self.lanes[index];
        slot.max_gap_ms = slot.max_gap_ms.max(inside);
        if let (Some(from_ms), Some(offset)) = (slot.last_frame_ms, first) {
            let to_ms = self.origin.saturating_add(offset);
            let duration_ms = to_ms.saturating_sub(from_ms);
            slot.max_gap_ms = slot.max_gap_ms.max(Some(duration_ms));
            if slot
                .longest_boundary
                .is_none_or(|old| old.duration_ms < duration_ms)
            {
                slot.longest_boundary = Some(Gap {
                    generation: self.generation.expect("begin before observe"),
                    destination: slot.destination,
                    from_ms,
                    to_ms,
                    duration_ms,
                });
            }
        }
        if let Some(offset) = last {
            slot.last_frame_ms = Some(self.origin.saturating_add(offset));
            slot.quiet_ms = self.duration.saturating_sub(offset);
        }
    }
}

/// Live reports repeat the last sealed minute. Commit it only once.
/// Re-evaluate the mutable minute from that checkpoint on every update.
#[derive(Default)]
pub struct Live {
    timeline: Timeline,
    previous: Option<(u64, u64)>,
}
impl Live {
    pub fn update(&mut self, generation: u64, report: &Report) -> Vec<Video> {
        if let Some(prev) = &report.previous
            && self.previous != Some((generation, prev.minute))
        {
            self.timeline.push(generation, prev);
            self.previous = Some((generation, prev.minute));
        }
        let mut current = self.timeline.clone();
        current.push(generation, &report.current);
        current.lanes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output_minutes::Lane;
    fn row(minute: u64, frame: Option<u64>) -> Minute {
        Minute {
            minute,
            duration_ms: PERIOD,
            closed: true,
            lanes: vec![Lane {
                id: "out0".into(),
                first_video_ms: frame,
                last_video_ms: frame,
                ..Default::default()
            }],
        }
    }
    #[test]
    fn empty_minutes_extend_tails_without_claiming_recovery() {
        let mut t = Timeline::default();
        t.push(1, &row(0, Some(59000)));
        t.push(1, &row(1, None));
        assert_eq!(t.lanes()[0].quiet_ms, 61000);
        assert_eq!(t.lanes()[0].max_gap_ms, None);
        t.push(1, &row(2, Some(4000)));
        let gap = t.lanes()[0].longest_boundary.unwrap();
        assert_eq!(
            (gap.from_ms, gap.to_ms, gap.duration_ms),
            (59000, 124000, 65000)
        );
        assert_eq!(t.lanes()[0].quiet_ms, 56000);
    }
    #[test]
    fn do_not_bridge_missing_rows_partial_minutes_or_attempts() {
        for (generation, index, closed, len) in [
            (1, 2, true, PERIOD),
            (2, 1, true, PERIOD),
            (1, 1, false, PERIOD),
            (1, 1, true, 59000),
        ] {
            let mut t = Timeline::default();
            let mut a = row(0, Some(58000));
            a.duration_ms = len;
            a.closed = closed;
            t.push(1, &a);
            t.push(generation, &row(index, Some(4000)));
            assert_eq!(t.lanes()[0].longest_boundary, None);
        }
    }
    #[test]
    fn repeating_live_checkpoint_is_idempotent_and_does_not_mix_targets() {
        let mut live = Live::default();
        let mut before = row(0, Some(55000));
        before.lanes.push(Lane {
            last_video_ms: Some(59990),
            ..Default::default()
        });
        let mut current = row(1, None);
        current.duration_ms = 4000;
        current.closed = false;
        current.lanes.push(Lane {
            first_video_ms: Some(30),
            last_video_ms: Some(3990),
            max_video_gap_ms: Some(50),
            ..Default::default()
        });
        let mut report = Report {
            previous: Some(before),
            current,
            observed_at_ms: 1,
        };
        let pending = live.update(3, &report);
        assert_eq!(pending[0].quiet_ms, 9000);
        assert_eq!(pending[1].quiet_ms, 10);
        assert_eq!(pending[1].max_gap_ms, Some(50));
        assert_eq!(pending, live.update(3, &report));
        let slot = &mut report.current.lanes[0];
        slot.first_video_ms = Some(3900);
        slot.last_video_ms = Some(3900);
        let updated = live.update(3, &report);
        assert_eq!(updated[0].max_gap_ms, Some(8900));
        assert_eq!(updated[0].quiet_ms, 100);
        assert_eq!(updated[1].longest_boundary.unwrap().duration_ms, 40);
        assert_eq!(updated, live.update(3, &report));
    }
}

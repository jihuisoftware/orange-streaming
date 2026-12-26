//! A heartbeat may miss the last packet of a minute. Repeat the closed
//! bucket alongside its successor until the next rollover.
use orange_program::output_minutes::{Lane, Minute, PERIOD, Report};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub(super) struct Tracker {
    start: Instant,
    current: Minute,
    previous: Option<Minute>,
}
impl Tracker {
    pub(super) fn new(ids: &[&str], target_fps: u32) -> Self {
        Self {
            start: Instant::now(),
            previous: None,
            current: Minute {
                minute: 0,
                duration_ms: 0,
                closed: false,
                lanes: ids
                    .iter()
                    .map(|id| Lane {
                        id: (*id).to_owned(),
                        target_fps,
                        ..Default::default()
                    })
                    .collect(),
            },
        }
    }
    fn advance(&mut self, ms: u64) {
        let minute = ms.saturating_sub(1) / PERIOD;
        if minute > self.current.minute {
            let lanes = self
                .current
                .lanes
                .iter()
                .map(|l| Lane {
                    id: l.id.clone(),
                    target_fps: l.target_fps,
                    ..Default::default()
                })
                .collect();
            self.current.closed = true;
            self.current.duration_ms = PERIOD;
            self.previous = Some(std::mem::replace(
                &mut self.current,
                Minute {
                    minute,
                    duration_ms: 0,
                    closed: false,
                    lanes,
                },
            ));
        }
        self.current.duration_ms = ms - minute * PERIOD;
    }
    pub(super) fn lane(&mut self, id: &str) -> Option<&mut Lane> {
        self.advance(self.start.elapsed().as_millis() as u64);
        self.current.lanes.iter_mut().find(|lane| lane.id == id)
    }
    pub(super) fn sent(&mut self, id: &str, bytes: usize, video: bool, skipped: u64) {
        let at = self.start.elapsed().as_millis() as u64;
        self.sent_at(id, bytes, video, skipped, at);
    }
    fn sent_at(&mut self, id: &str, bytes: usize, video: bool, skipped: u64, at: u64) {
        self.advance(at);
        let offset = self.current.duration_ms;
        if let Some(lane) = self.current.lanes.iter_mut().find(|l| l.id == id) {
            lane.bytes += bytes as u64;
            lane.skipped_frames += skipped;
            if video {
                lane.frames += 1;
                lane.first_video_ms.get_or_insert(offset);
                if let Some(old) = lane.last_video_ms.replace(offset) {
                    lane.max_video_gap_ms = lane.max_video_gap_ms.max(Some(offset - old));
                }
            }
        }
    }
    pub(super) fn report(&mut self, sealed: bool) -> Report {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        self.sample(self.start.elapsed().as_millis() as u64, now, sealed)
    }
    fn sample(&mut self, ms: u64, now: u64, closed: bool) -> Report {
        self.advance(ms);
        let mut current = self.current.clone();
        current.closed = closed;
        Report {
            current,
            previous: self.previous.clone(),
            observed_at_ms: now,
        }
    }
}
#[test]
fn wall_clock_rate_does_not_mask_producer_stalls_or_reuse_an_earlier_minute() {
    let mut t = Tracker::new(&["target"], 25);
    t.sent_at("target", 100, true, 0, 5000);
    t.sent_at("target", 50, false, 0, 5500);
    t.sent_at("target", 100, true, 0, 6000);
    let prior = t.sample(6010, 9, false);
    let lane = &prior.current.lanes[0];
    assert_eq!(lane.send_fps(), Some(1.));
    assert_eq!(lane.max_video_gap_ms, Some(1000));
    assert_eq!((lane.frames, lane.bytes, lane.skipped_frames), (2, 250, 0));
    t.sent_at("target", 100, true, 6, PERIOD + 1);
    let next = t.sample(PERIOD + 10, 10, false);
    assert!(next.valid_after(&["target".into()], Some(&prior)));
    let fresh = &next.current.lanes[0];
    assert_eq!((fresh.frames, fresh.skipped_frames), (1, 6));
    assert_eq!(fresh.send_fps(), None);
    assert!(fresh.max_video_gap_ms.is_none());
}
#[test]
fn frozen_slot_order_no_double_count_across_a_day_and_final_partial_minute() {
    let mut tracker = Tracker::new(&["z", "a"], 25);
    let ids = ["z".to_owned(), "a".to_owned()];
    let mut last = None;
    for m in 0..1440 {
        tracker.advance(m * PERIOD + 1);
        tracker.current.lanes[0].bytes = 500 + m;
        tracker.current.lanes[1].retries = m % 2;
        let r = tracker.sample((m + 1) * PERIOD, 1700000000000 + (m + 1) * PERIOD, false);
        assert!(r.valid_after(&ids, last.as_ref()));
        assert_eq!(r.current.minute, m);
        assert_eq!(r.current.lanes[1].bytes, 0);
        if let Some(p) = &r.previous {
            assert_eq!(p.minute, m - 1);
            assert!(p.closed);
            assert_eq!(p.lanes[0].bytes, 499 + m);
        }
        last = Some(r);
    }
    let finish = tracker.sample(1440 * PERIOD + 125, 1700086400125, true);
    assert!(finish.valid_after(&ids, last.as_ref()));
    assert_eq!(finish.current.duration_ms, 125);
    assert!(finish.current.closed);
    assert!(finish.current.lanes[0].mean_queue().is_none());
    assert_eq!(finish.previous.unwrap().minute, 1439);
}

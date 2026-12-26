//! One clock per publishing connection. Each track is written only by
//! its sender. Snapshot polling never takes a lock on that sender.
use orange_program::viewing::Tracks;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

pub struct Delivery {
    pub id: i64,
    start: Instant,
    video: AtomicU64,
    audio: AtomicU64,
}

impl Delivery {
    pub fn new(id: i64, start: Instant) -> Self {
        Self {
            id,
            start,
            video: AtomicU64::new(0),
            audio: AtomicU64::new(0),
        }
    }
    fn elapsed(&self, at: Instant) -> u64 {
        at.saturating_duration_since(self.start).as_millis() as u64
    }
    pub fn sent(&self, video: bool, at: Instant) {
        // Reserve zero for a track which has never sent media.
        let track = if video { &self.video } else { &self.audio };
        track.store(self.elapsed(at).saturating_add(1), Ordering::Relaxed);
    }
    pub fn tracks(&self, now: Instant) -> Tracks {
        let elapsed_ms = self.elapsed(now);
        let age = |track: &AtomicU64| {
            track
                .load(Ordering::Relaxed)
                .checked_sub(1)
                .map(|ms| elapsed_ms.saturating_sub(ms))
        };
        Tracks {
            elapsed_ms,
            video_age_ms: age(&self.video),
            audio_age_ms: age(&self.audio),
        }
    }
}

#[test]
fn clocks_follow_completed_writes_and_are_not_shared_with_a_replacement() {
    use orange_program::viewing::Gap;
    use std::time::Duration;
    let start = Instant::now();
    let after = |ms| start + Duration::from_millis(ms);
    let link = Delivery::new(1, start);
    assert_eq!(link.tracks(start).latest_ms(), None);
    link.sent(true, start);
    link.sent(false, after(3100));
    assert_eq!(link.tracks(after(3110)).gap(), Some(Gap::Video));
    assert_eq!(link.tracks(after(3110)).latest_ms(), Some(10));
    link.sent(true, after(3110));
    assert_eq!(link.tracks(after(3110)).gap(), None);
    assert_eq!(link.tracks(after(6111)).gap(), Some(Gap::Both));
    let replacement = Delivery::new(2, after(6111));
    assert_eq!(replacement.tracks(after(6112)).audio_age_ms, None);
}

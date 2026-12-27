//! Packet observations over the structurally recoverable prefix only.
//! Presentation spans include composition offsets. Decode intervals stay
//! in packet order, so B pictures cannot be mistaken for discontinuities.
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct TrackTiming {
    pub first_pts_us: Option<i64>,
    pub end_us: Option<i64>,
    pub longest_interval_us: u64,
    pub longest_interval_at_us: Option<u64>,
    pub large_intervals: u64,
    pub duplicates: u64,
    pub reversals: u64,
    pub first_irregular_us: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct Timing {
    pub video: TrackTiming,
    pub audio: TrackTiming,
    pub audio_rate: Option<u32>,
    pub estimated_video_fps: Option<u32>,
}

impl Timing {
    /// Difference in packet coverage, never an estimate of perceived lip sync.
    pub fn tail_us(&self) -> Option<i64> {
        self.audio.end_us?.checked_sub(self.video.end_us?)
    }

    pub fn unusual_tail(&self) -> bool {
        self.audio_rate
            .zip(self.tail_us())
            .is_some_and(|(rate, delta)| {
                rate > 0 && !(-2000..=unit_us(rate) as i64 + 2000).contains(&delta)
            })
    }
}

fn unit_us(rate: u32) -> u64 {
    (1_024_000_000 + u64::from(rate) / 2) / u64::from(rate)
}

#[derive(Clone, Default)]
struct Track {
    timing: TrackTiming,
    previous: Option<u64>,
}

impl Track {
    fn packet(&mut self, dts: u64, pts: i64, end: i64, limit: u64) -> Option<u64> {
        let t = &mut self.timing;
        t.first_pts_us = Some(t.first_pts_us.map_or(pts, |v| v.min(pts)));
        t.end_us = Some(t.end_us.map_or(end, |v| v.max(end)));
        let prev = self.previous.replace(dts)?;
        let interval = dts.saturating_sub(prev);
        if interval > t.longest_interval_us {
            t.longest_interval_us = interval;
            t.longest_interval_at_us = Some(prev);
        }
        if dts < prev {
            t.reversals += 1;
        } else if dts == prev {
            t.duplicates += 1;
        } else if interval > limit {
            t.large_intervals += 1;
        } else {
            return Some(interval);
        }
        t.first_irregular_us.get_or_insert(prev);
        Some(interval)
    }

    fn finish(mut self) -> TrackTiming {
        if self.timing.reversals + self.timing.duplicates > 0 {
            self.timing.end_us = None;
        }
        self.timing
    }
}

#[derive(Clone, Default)]
pub(super) struct Scan {
    video: Track,
    audio: Track,
    rate: Option<u32>,
    configured: bool,
    intervals: u64,
    at_25: u64,
    at_30: u64,
    last_cadence: Option<u32>,
}

impl Scan {
    pub fn configure(&mut self, rate: Option<u32>) {
        // Mixed or unsupported configurations cannot yield one AAC clock.
        if !self.configured || self.rate != rate {
            self.rate = if self.configured { None } else { rate };
        }
        self.configured = true;
    }

    pub fn flv(&mut self, kind: u8, ms: u32, data: &[u8]) {
        let dts = u64::from(ms) * 1000;
        if kind == 8 {
            self.audio(dts);
            return;
        }
        let cts = i32::from_be_bytes([data[2], data[3], data[4], 0]) >> 8;
        let pts = dts as i64 + i64::from(cts) * 1000;
        // FLV omits durations. Track just the two Orange programme rates.
        if let Some(interval) = self.video.packet(dts, pts, pts, 99_999) {
            self.intervals += 1;
            self.last_cadence = match interval {
                40_000 => {
                    self.at_25 += 1;
                    Some(25)
                }
                33_000 | 34_000 => {
                    self.at_30 += 1;
                    Some(30)
                }
                _ => None,
            };
        }
    }

    fn audio(&mut self, dts: u64) {
        let unit = self.rate.map(unit_us);
        self.audio.packet(
            dts,
            dts as i64,
            (dts + unit.unwrap_or(0)) as i64,
            unit.map_or(u64::MAX, |n| n + 2000),
        );
    }

    pub fn mp4(&mut self, video: bool, dts: u64, duration: u32, cts: i32, scale: u64) {
        // The caller validated the end against the 32-bit movie duration.
        let us = |n: i64| (n * 1_000_000) / scale as i64;
        let start = us(dts as i64) as u64;
        if video {
            let pts = dts as i64 + i64::from(cts);
            self.video
                .packet(start, us(pts), us(pts + i64::from(duration)), 99_999);
        } else {
            // A long MP4 sample duration can stretch across missing AAC units.
            // Each actual AAC-LC unit covers only 1024 samples.
            self.audio(start);
        }
    }

    pub fn finish(self, flv: bool) -> Timing {
        let mut video = self.video.finish();
        let mut audio = self.audio.finish();
        if self.rate.is_none() {
            audio.end_us = None;
        }
        let mut estimated_video_fps = None;
        if flv {
            estimated_video_fps = self.last_cadence.filter(|fps| {
                let matches = if *fps == 25 { self.at_25 } else { self.at_30 };
                matches >= 3 && matches * 4 >= self.intervals * 3
            });
            video.end_us = video
                .end_us
                .zip(estimated_video_fps)
                .map(|(pts, fps)| pts + 1_000_000 / i64::from(fps));
        }
        Timing {
            video,
            audio,
            audio_rate: self.rate,
            estimated_video_fps,
        }
    }
}

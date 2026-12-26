//! Nominal media volume. No address, device, secret or recording path is
//! included. Rates are decimal kilobits per second, sizes are bytes.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capacity {
    pub destinations: u8,
    pub loopback: u8,
    /// None for upstream passthrough, even when the scene editor has a profile.
    pub video_kbps: Option<u32>,
    pub recording: Option<Space>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Space {
    /// Available at the time of preflight, after subtracting the reserve.
    pub usable_bytes: Option<u64>,
    pub segment_seconds: u32,
    pub keep_recent: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Estimate {
    pub per_stream_kbps: u64,
    pub total_kbps: u64,
    pub network_kbps: u64,
    pub network_bytes: u64,
    pub recording_bytes: Option<u64>,
    pub recording_shortfall: Option<u64>,
}

impl Capacity {
    pub fn estimate(self, minutes: u32, upstream_kbps: u32) -> Option<Estimate> {
        if self.loopback > self.destinations || self.destinations > 16 || minutes == 0 {
            return None;
        }
        let per_stream_kbps = match self.video_kbps {
            Some(rate) => u64::from(rate) + u64::from(crate::video::AAC_KBPS),
            None if upstream_kbps > 0 => u64::from(upstream_kbps),
            None => return None,
        };
        let seconds = u64::from(minutes) * 60;
        let bytes = |rate: u64, duration: u64| rate.saturating_mul(125).saturating_mul(duration);
        let total_kbps = per_stream_kbps * u64::from(self.destinations);
        let network_kbps = per_stream_kbps * u64::from(self.destinations - self.loopback);
        let recording_bytes = self.recording.map(|space| {
            // At rollover, the in-progress part coexists with all retained
            // complete parts. Segment boundaries may move to the next IDR.
            let window = space.keep_recent.map_or(seconds, |n| {
                (u64::from(n) + 1) * u64::from(space.segment_seconds)
            });
            bytes(per_stream_kbps, seconds.min(window))
        });
        Some(Estimate {
            per_stream_kbps,
            total_kbps,
            network_kbps,
            network_bytes: bytes(network_kbps, seconds),
            recording_bytes,
            recording_shortfall: recording_bytes
                .zip(self.recording.and_then(|r| r.usable_bytes))
                .map(|(need, free)| need.saturating_sub(free)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_outputs() -> Capacity {
        Capacity {
            video_kbps: Some(2500),
            destinations: 2,
            loopback: 0,
            recording: Some(Space {
                usable_bytes: Some(1_000_000_000),
                segment_seconds: 60,
                keep_recent: None,
            }),
        }
    }
    #[test]
    fn shared_encoder_still_sends_each_copy_and_records_only_once() {
        let rate = two_outputs().estimate(60, 8000).unwrap();
        assert_eq!((rate.total_kbps, rate.network_kbps), (5192, 5192));
        assert_eq!(rate.network_bytes, 2_336_400_000);
        assert_eq!(rate.recording_bytes, Some(1_168_200_000));
        assert_eq!(rate.recording_shortfall, Some(168_200_000));
        let rehearsal = Capacity {
            destinations: 0,
            ..two_outputs()
        }
        .estimate(60, 0)
        .unwrap();
        assert_eq!((rehearsal.total_kbps, rehearsal.network_bytes), (0, 0));
        assert_eq!(rehearsal.recording_bytes, rate.recording_bytes);
    }

    #[test]
    fn external_rate_is_explicit_and_local_receivers_do_not_cost_upload() {
        let mut spec = Capacity {
            video_kbps: None,
            loopback: 1,
            recording: None,
            ..two_outputs()
        };
        assert_eq!(spec.estimate(1, 0), None);
        let rate = spec.estimate(1, 3000).unwrap();
        assert_eq!(
            (rate.total_kbps, rate.network_kbps, rate.network_bytes),
            (6000, 3000, 22_500_000)
        );
        assert_eq!(rate.recording_bytes, None);
        spec.loopback = 2;
        assert_eq!(spec.estimate(1, 3000).unwrap().network_kbps, 0);
        spec.loopback = 3;
        assert!(spec.estimate(1, 3000).is_none());
    }

    #[test]
    fn rolling_estimate_includes_the_open_segment_and_respects_short_shows() {
        let mut spec = two_outputs();
        let space = spec.recording.as_mut().unwrap();
        space.keep_recent = Some(2);
        space.usable_bytes = None;
        let estimate = spec.estimate(240, 0).unwrap();
        assert_eq!(estimate.recording_bytes, Some(58_410_000));
        assert_eq!(estimate.recording_shortfall, None);
        assert_eq!(
            spec.estimate(1, 0).unwrap().recording_bytes,
            Some(19_470_000)
        );
        assert_eq!(estimate.network_bytes, 9_345_600_000);
    }
}

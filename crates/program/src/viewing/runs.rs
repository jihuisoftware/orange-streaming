//! A run covers completed payload writes on one connection, measured on the
//! worker's monotonic clock. Configuration packets and socket close don't count.
use super::SEND_PROGRESS_MS;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PacketRun {
    pub first_ms: u64,
    pub last_ms: u64,
    pub packets: u64,
    pub max_gap_ms: u64,
}

impl PacketRun {
    pub fn valid(self) -> bool {
        let Some(length) = self.last_ms.checked_sub(self.first_ms) else {
            return false;
        };
        self.packets > 0
            && self.packets <= i64::MAX as u64
            && self.last_ms <= i64::MAX as u64
            && self.max_gap_ms <= SEND_PROGRESS_MS
            && self.max_gap_ms <= length
            && length <= (self.packets - 1).saturating_mul(self.max_gap_ms)
    }
}

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MediaRuns {
    pub video: Option<PacketRun>,
    pub audio: Option<PacketRun>,
}

impl MediaRuns {
    /// Returns the replaced track so its last packet is durably reported
    /// even if the sender was completely idle between status reports.
    pub fn sent(&mut self, video: bool, at_ms: u64) -> Option<Self> {
        let slot = if video {
            &mut self.video
        } else {
            &mut self.audio
        };
        if let Some(run) = slot {
            let gap = at_ms.checked_sub(run.last_ms)?;
            if gap <= SEND_PROGRESS_MS {
                run.max_gap_ms = run.max_gap_ms.max(gap);
                run.last_ms = at_ms;
                run.packets += 1;
                return None;
            }
        }
        let old = slot.replace(PacketRun {
            first_ms: at_ms,
            last_ms: at_ms,
            packets: 1,
            max_gap_ms: 0,
        })?;
        Some(if video {
            Self {
                video: Some(old),
                audio: None,
            }
        } else {
            Self {
                video: None,
                audio: Some(old),
            }
        })
    }

    /// A fresh audio packet cannot extend a video interval or vice versa.
    pub fn simultaneous(self) -> Option<(u64, u64)> {
        let (v, a) = (self.video?, self.audio?);
        let from = v.first_ms.max(a.first_ms);
        let to = v.last_ms.min(a.last_ms);
        (v.valid() && a.valid() && from < to).then_some((from, to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_are_per_track_and_use_writes_not_a_watchdog_tick() {
        let mut r = MediaRuns::default();
        for (v, t) in [
            (true, 0),
            (false, 1),
            (false, 1),
            (true, 3000),
            (false, 3001),
            (false, 6001),
        ] {
            assert_eq!(r.sent(v, t), None);
        }
        assert_eq!(r.simultaneous(), Some((1, 3000)));
        let old = r.sent(true, 6001).unwrap();
        assert_eq!(old.video.unwrap().max_gap_ms, 3000);
        assert_eq!(old.audio, None);
        assert_eq!(r.simultaneous(), None);
        let before = r;
        assert_eq!(r.sent(true, 5999), None);
        assert_eq!(r, before);
        r.sent(true, 6011);
        r.sent(false, 6020);
        assert_eq!(r.simultaneous(), Some((6001, 6011)));
        assert_eq!(r.audio.unwrap().packets, 5);
        assert_eq!(r.video.unwrap().packets, 2);
    }

    #[test]
    fn reject_unsubstantiated_durations() {
        let r = PacketRun {
            first_ms: 3,
            last_ms: 3004,
            packets: 3,
            max_gap_ms: 2000,
        };
        assert!(r.valid());
        for bad in [
            PacketRun { packets: 0, ..r },
            PacketRun { packets: 2, ..r },
            PacketRun {
                max_gap_ms: 3001,
                ..r
            },
            PacketRun { last_ms: 2, ..r },
            PacketRun {
                last_ms: u64::MAX,
                ..r
            },
            PacketRun { max_gap_ms: 0, ..r },
        ] {
            assert!(!bad.valid());
        }
    }
}

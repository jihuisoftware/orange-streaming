//! Delivery clocks are local transport evidence, not viewer observations.
use super::SEND_PROGRESS_MS;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Tracks {
    pub elapsed_ms: u64,
    pub video_age_ms: Option<u64>,
    pub audio_age_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gap {
    Video,
    Audio,
    Both,
}

impl Tracks {
    pub fn aged(self, delay: u64) -> Self {
        Self {
            elapsed_ms: self.elapsed_ms.saturating_add(delay),
            video_age_ms: self.video_age_ms.map(|v| v.saturating_add(delay)),
            audio_age_ms: self.audio_age_ms.map(|v| v.saturating_add(delay)),
        }
    }
    pub fn latest_ms(self) -> Option<u64> {
        self.video_age_ms.into_iter().chain(self.audio_age_ms).min()
    }
    pub fn gap(self) -> Option<Gap> {
        let stale = |age: Option<u64>| age.unwrap_or(self.elapsed_ms) > SEND_PROGRESS_MS;
        match (stale(self.video_age_ms), stale(self.audio_age_ms)) {
            (true, true) => Some(Gap::Both),
            (true, false) => Some(Gap::Video),
            (false, true) => Some(Gap::Audio),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn traffic_on_one_track_does_not_refresh_the_other() {
        let s = Tracks {
            elapsed_ms: 3000,
            video_age_ms: Some(30),
            audio_age_ms: None,
        };
        assert_eq!(s.gap(), None);
        assert_eq!(s.aged(1).gap(), Some(Gap::Audio));
        assert_eq!(s.aged(1).latest_ms(), Some(31));
        assert_eq!(s.aged(u64::MAX).gap(), Some(Gap::Both));
        let next = Tracks {
            video_age_ms: Some(3600),
            audio_age_ms: Some(35),
            elapsed_ms: 7500,
        };
        assert_eq!(next.gap(), Some(Gap::Video));
        assert_eq!(next.latest_ms(), Some(35));
    }
}

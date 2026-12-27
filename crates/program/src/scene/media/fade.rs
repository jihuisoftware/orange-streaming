//! Independent linear amplitude and opacity ramps on the excerpt clock.
//! A short excerpt scales both edges by the same factor to preserve their ratio.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fade {
    pub in_ms: u16,
    pub out_ms: u16,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fades {
    #[serde(skip_serializing_if = "Fade::off")]
    pub audio: Fade,
    #[serde(skip_serializing_if = "Fade::off")]
    pub video: Fade,
}

impl Fades {
    pub fn off(&self) -> bool {
        self.audio.off() && self.video.off()
    }

    pub(super) fn validate(self, video: bool) -> Result<(), &'static str> {
        if !video && !self.video.off() {
            return Err("纯音频素材不能设置画面淡入淡出");
        }
        for f in [self.audio, self.video] {
            if f.in_ms.max(f.out_ms) > Fade::MAX_MS {
                return Err("素材的单次淡入或淡出最长 60 秒");
            }
        }
        Ok(())
    }
}

impl Fade {
    pub const MAX_MS: u16 = 60_000;

    pub fn off(&self) -> bool {
        self.in_ms == 0 && self.out_ms == 0
    }

    pub fn lengths(self, duration: u64) -> [u64; 2] {
        let a = u64::from(self.in_ms) * 48;
        let b = u64::from(self.out_ms) * 48;
        let span = duration.saturating_sub(1);
        if a + b <= span {
            return [a, b];
        }
        let first = span * a / (a + b);
        [first, span - first]
    }

    // The first and last samples are silent when their fade is enabled.
    // Divisors are nonzero by construction, even for one-sample sources.
    fn scale([a, b]: [u64; 2], at: u64, duration: u64, value: i64) -> i64 {
        if at >= duration {
            return 0;
        }
        let left = duration - 1 - at;
        if at < a {
            value * at as i64 / a as i64
        } else if left < b {
            value * left as i64 / b as i64
        } else {
            value
        }
    }

    /// Opacity in basis points, before layout opacity and any scene transition.
    pub fn opacity(self, at: u64, duration: u64) -> u32 {
        Self::scale(self.lengths(duration), at, duration, 10_000) as u32
    }

    /// The decoder pads very short files to a block and may fill part of
    /// the last block from the next loop. Neither changes the excerpt length.
    pub fn apply(self, pcm: &mut [i16], mut at: u64, period: u64, duration: u64) {
        if self.off() {
            return;
        }
        let edges = self.lengths(duration);
        for sample in pcm {
            if at == period {
                at = 0;
            }
            *sample = Self::scale(edges, at, duration, i64::from(*sample)) as i16;
            at = at.saturating_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::media::{Clip, Format, MediaFile};
    #[test]
    fn fades_are_optional_bounded_and_checked_against_the_media_kind() {
        let mut clip = Clip::new(MediaFile {
            format: Format::Wav,
            digest: "a".repeat(64),
        });
        let old = serde_json::to_value(&clip).unwrap();
        assert!(old.get("fades").is_none());
        assert_eq!(serde_json::from_value::<Clip>(old).unwrap(), clip);
        clip.fades.video.in_ms = 1000;
        assert!(clip.validate().is_err());
        clip.file.format = Format::Mp4;
        clip.fades.audio.out_ms = 60_001;
        assert!(clip.validate().is_err());
        clip.fades.audio.out_ms = 60_000;
        assert!(clip.validate().is_ok());
        let json = serde_json::to_value(&clip).unwrap();
        assert_eq!(serde_json::from_value::<Clip>(json).unwrap(), clip);
        assert!(serde_json::from_str::<Fades>(r#"{"audio":{"in_seconds":1}}"#).is_err());
    }

    #[test]
    fn short_selections_reach_full_gain_and_fractional_loops_restart_at_zero() {
        let f = Fade {
            in_ms: 3000,
            out_ms: 1000,
        };
        assert_eq!(f.lengths(4001), [3000, 1000]);
        for (at, opacity) in [(0, 0), (1500, 5000), (3000, 10000), (3500, 5000), (4000, 0)] {
            assert_eq!(f.opacity(at, 4001), opacity);
        }
        let mut pcm = [-30_000; 6];
        f.apply(&mut pcm, 3998, 4001, 4001);
        assert_eq!(pcm, [-60, -30, 0, 0, -10, -20]);
        let mut padded = [24_000; 8];
        f.apply(&mut padded, 3999, 4005, 4001);
        assert_eq!(padded, [24, 0, 0, 0, 0, 0, 0, 8]);
        let mut plain = [i16::MIN, i16::MAX];
        Fade::default().apply(&mut plain, 0, 2, 2);
        assert_eq!(plain, [i16::MIN, i16::MAX]);
    }
}

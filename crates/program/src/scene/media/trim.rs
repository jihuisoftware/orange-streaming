//! Playback windows retain the complete immutable original in the media
//! library. The start is inclusive and the end is exclusive.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Trim {
    pub start_ms: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u32>,
}
impl Trim {
    // Every loop must span at least one block at either supported frame rate.
    pub const MIN_MS: u64 = 40;

    pub fn full(&self) -> bool {
        *self == Self::default()
    }
    pub fn start(self) -> u64 {
        u64::from(self.start_ms) * 48
    }
    pub(super) fn validate(self) -> Result<(), &'static str> {
        if self
            .end_ms
            .is_some_and(|end| u64::from(end) < u64::from(self.start_ms) + Self::MIN_MS)
        {
            Err("播放区间至少需要 40 毫秒，请检查入点和出点")
        } else {
            Ok(())
        }
    }

    /// Resolve against the actual container duration before publishing
    /// the first decoded block. Keep fractional final milliseconds intact.
    pub fn duration(self, file_samples: u64) -> Result<u64, &'static str> {
        self.validate()?;
        if self.start() >= file_samples {
            return Err("入点超出素材时长");
        }
        let end = self.end_ms.map_or(file_samples, |n| u64::from(n) * 48);
        if end > file_samples {
            return Err("出点超出素材时长");
        }
        let samples = end - self.start();
        if !self.full() && samples < Self::MIN_MS * 48 {
            return Err("所选片段不足 40 毫秒");
        }
        Ok(samples)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::media::{Clip, Format, MediaFile};

    #[test]
    fn checks_exact_boundaries_and_preserves_untrimmed_serialization() {
        let range = Trim {
            start_ms: 1000,
            end_ms: Some(1040),
        };
        assert_eq!(range.start(), 48_000);
        assert_eq!(range.duration(49920), Ok(1920));
        assert!(range.duration(49919).is_err());
        let suffix = Trim {
            end_ms: None,
            ..range
        };
        assert_eq!(suffix.duration(49921), Ok(1921));
        assert!(suffix.duration(49919).is_err());
        assert!(suffix.duration(48000).is_err());
        assert_eq!(Trim::default().duration(901), Ok(901));
        for end_ms in [0, 999, 1000, 1039] {
            assert!(
                Trim {
                    end_ms: Some(end_ms),
                    ..range
                }
                .duration(50000)
                .is_err()
            );
        }
        assert!(
            Trim {
                start_ms: u32::MAX,
                end_ms: Some(u32::MAX)
            }
            .validate()
            .is_err()
        );
        let mut clip = Clip::new(MediaFile {
            format: Format::Mp4,
            digest: "b".repeat(64),
        });
        let old = serde_json::to_value(&clip).unwrap();
        assert!(old.get("trim").is_none());
        assert_eq!(serde_json::from_value::<Clip>(old).unwrap(), clip);
        let mut other = clip.clone();
        other.trim = range;
        assert_ne!(other.source_key(), clip.source_key());
        clip.trim = range;
        assert_eq!(
            serde_json::from_slice::<Clip>(&serde_json::to_vec(&clip).unwrap()).unwrap(),
            clip
        );
        clip.trim.end_ms = Some(1000);
        assert!(clip.validate().is_err());
    }
}

//! An interruption measurement belongs to one approved storage recovery.
//! Wall-clock latency and the source decode timestamps use separate clocks.
use crate::recording::Fault;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryReport {
    pub run: u64,
    pub cause: Fault,
    pub from_part: u32,
    pub resumed_part: Option<u32>,
    pub requested_idr: bool,
    pub keyframe_ms: Option<u64>,
    pub elapsed_ms: u64,
    pub discarded_video: u64,
    pub video_interval_ms: Option<u32>,
    pub failure: Option<Fault>,
}

impl RecoveryReport {
    /// Only finished attempts may enter history or a portable export.
    pub fn valid(self) -> bool {
        self.run > 0
            && self.from_part > 0
            && self.from_part < u32::MAX
            && matches!(
                self.cause,
                Fault::Directory
                    | Fault::Write
                    | Fault::DiskFull
                    | Fault::Sync
                    | Fault::SpaceUnknown
                    | Fault::Reserve
            )
            && self.keyframe_ms.is_none_or(|ms| ms <= self.elapsed_ms)
            && self
                .video_interval_ms
                .is_none_or(|ms| ms <= i32::MAX as u32 && self.keyframe_ms.is_some())
            && match (self.resumed_part, self.failure) {
                (Some(part), None) => self.keyframe_ms.is_some() && part == self.from_part + 1,
                (None, Some(_)) => true,
                _ => false,
            }
    }

    pub fn description(self) -> String {
        let outcome = if let Some(part) = self.resumed_part {
            format!("备用目录第 {part} 段 · 恢复用时 {} ms", self.elapsed_ms)
        } else {
            format!("未能恢复 · 等待 {} ms", self.elapsed_ms)
        };
        let key = self.keyframe_ms.map_or_else(
            || "未收到关键帧".to_owned(),
            |ms| format!("等待关键帧 {ms} ms"),
        );
        let interval = self
            .video_interval_ms
            .map_or_else(String::new, |ms| format!(" · 视频包间隔 {ms} ms"));
        format!(
            "第 {} 次录制 · {outcome} · {key} · 跳过 {} 个视频包{interval}",
            self.run, self.discarded_video
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_consistent_backup_outcomes_are_portable() {
        let ok = RecoveryReport {
            run: 1,
            cause: Fault::Write,
            from_part: 2,
            resumed_part: Some(3),
            requested_idr: true,
            keyframe_ms: Some(45),
            elapsed_ms: 78,
            discarded_video: 2,
            video_interval_ms: Some(120),
            failure: None,
        };
        assert!(ok.valid());
        assert!(ok.description().contains("视频包间隔 120 ms"));
        let failed = RecoveryReport {
            failure: Some(Fault::Directory),
            resumed_part: None,
            ..ok
        };
        assert!(failed.valid());
        for bad in [
            RecoveryReport { run: 0, ..ok },
            RecoveryReport {
                cause: Fault::Audio,
                ..ok
            },
            RecoveryReport {
                from_part: u32::MAX,
                ..ok
            },
            RecoveryReport {
                resumed_part: Some(4),
                ..ok
            },
            RecoveryReport {
                keyframe_ms: Some(79),
                ..ok
            },
            RecoveryReport {
                video_interval_ms: Some(u32::MAX),
                ..ok
            },
            RecoveryReport {
                keyframe_ms: None,
                ..ok
            },
            RecoveryReport {
                failure: Some(Fault::Write),
                ..ok
            },
            RecoveryReport {
                failure: None,
                ..failed
            },
        ] {
            assert!(!bad.valid());
        }
        let mut raw = serde_json::to_value(ok).unwrap();
        raw["folder"] = "private".into();
        assert!(serde_json::from_value::<RecoveryReport>(raw).is_err());
    }
}

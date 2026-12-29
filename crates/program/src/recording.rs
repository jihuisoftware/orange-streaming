//! A local recording destination is never a network publish target.
use crate::canvas::Canvas;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
pub mod avc;
pub mod mp4;
pub mod recovery;
pub mod retention;
pub mod split;
pub const MIN_RESERVE_MIB: u32 = 32;
pub const MAX_RESERVE_MIB: u32 = 1024 * 1024;
pub const MIB: u64 = 1024 * 1024;
fn default_reserve() -> u32 {
    MIN_RESERVE_MIB
}
fn legacy_reserve(n: &u32) -> bool {
    *n == MIN_RESERVE_MIB
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    Directory,
    Reserve,
    SpaceUnknown,
    DiskFull,
    Write,
    Sync,
    Container,
    QueueBytes,
    QueuePackets,
    Audio,
    Video,
    Writer,
}
impl Fault {
    pub fn label(self) -> &'static str {
        match self {
            Self::Directory => "录像目录不可用或无法创建文件，请换到可写目录",
            Self::Reserve => "剩余空间低于录像预留值，请释放空间或选择其他磁盘",
            Self::SpaceUnknown => "无法确认录像预留空间，请检查目录和磁盘状态",
            Self::DiskFull => "录像磁盘已满，请更换磁盘并检查最后一段",
            Self::Write => "录像写入失败，请检查磁盘和目录权限",
            Self::Sync => "录像收尾写入失败，请检查最后一段并尝试恢复副本",
            Self::Container => "音视频数据不符合录像容器要求",
            Self::QueueBytes => "录像待写数据达到容量上限，请换用更快的磁盘",
            Self::QueuePackets => "录像待写包数达到上限，请检查磁盘写入速度",
            Self::Audio => "录像音轨编码失败，本次录制已停止",
            Self::Video => "净版录像编码失败，已停止录像。本场不会改录推流画面。",
            Self::Writer => "录像写入线程异常退出，请检查最后一段",
        }
    }
}

/// One recording attempt. The portable report never contains paths or raw errors.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clean: bool,
    pub number: u64,
    pub container: Container,
    pub canvas: Option<Canvas>,
    pub reserve_mib: u32,
    pub last_free_mib: Option<u64>,
    pub parts: u32,
    pub bytes: u64,
    pub duration_ms: u64,
    pub peak_queued_bytes: usize,
    pub peak_queued_packets: usize,
    pub max_write_ms: u64,
    pub fault: Option<Fault>,
    pub closed: bool,
    pub retention_failed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Container {
    #[default]
    Flv,
    Mp4,
}
impl Container {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Flv => "flv",
            Self::Mp4 => "mp4",
        }
    }
    fn legacy(&self) -> bool {
        *self == Self::Flv
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recording {
    /// Fixed at launch for native scenes. Replays use this same view.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clean: bool,
    #[serde(default = "default_reserve", skip_serializing_if = "legacy_reserve")]
    pub reserve_mib: u32,
    /// An explicit, per-run opt-in. None always preserves every segment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_recent: Option<u16>,
    #[serde(default, skip_serializing_if = "Container::legacy")]
    pub container: Container,
    pub directory: PathBuf,
    /// None keeps the original dimensions of an incoming RTMP stream.
    pub canvas: Option<Canvas>,
    pub segment_seconds: u32,
}

impl Recording {
    pub fn reserve_bytes(&self) -> u64 {
        u64::from(self.reserve_mib) * MIB
    }
    pub fn check_space(&self, free: Option<u64>) -> Result<(), Fault> {
        match free {
            Some(n) if n < self.reserve_bytes() => Err(Fault::Reserve),
            None if self.reserve_mib > MIN_RESERVE_MIB => Err(Fault::SpaceUnknown),
            _ => Ok(()),
        }
    }
    pub fn validate(&self, generated: bool) -> Result<(), &'static str> {
        if !(MIN_RESERVE_MIB..=MAX_RESERVE_MIB).contains(&self.reserve_mib) {
            return Err("录像预留空间应为 32–1048576 MiB");
        }
        if self.keep_recent.is_some_and(|n| !(1..=100).contains(&n)) {
            return Err("滚动保留段数应为 1 到 100");
        }
        #[cfg(not(windows))]
        if self.keep_recent.is_some() {
            return Err("此平台尚不支持安全滚动保留");
        }
        if !self.directory.is_absolute() || self.directory.as_os_str().len() > 2048 {
            return Err("请选择本机录像目录");
        }
        if self.clean && !generated {
            return Err("外部转推不支持净版录像");
        }
        if self.canvas.is_some() != generated {
            return Err("录像画幅与节目源不匹配");
        }
        if !(2..=86400).contains(&self.segment_seconds) {
            return Err("录像分段长度应为 2 到 86400 秒");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_settings_never_enable_expiration_or_change_file_type() {
        let dir = tempfile::tempdir().unwrap();
        let data =
            serde_json::json!({"canvas":"landscape","segment_seconds":300,"directory":dir.path()});
        let mut r: Recording = serde_json::from_value(data.clone()).unwrap();
        assert!(r.keep_recent.is_none());
        assert_eq!(r.container, Container::Flv);
        assert_eq!(serde_json::to_value(&r).unwrap(), data);
        assert_eq!(r.reserve_mib, 32);
        assert_eq!(r.check_space(None), Ok(()));
        r.reserve_mib = 1024;
        assert!(r.validate(true).is_ok());
        assert_eq!(r.check_space(None), Err(Fault::SpaceUnknown));
        assert_eq!(r.check_space(Some(1024 * MIB - 1)), Err(Fault::Reserve));
        assert_eq!(r.check_space(Some(1024 * MIB)), Ok(()));
        for value in [0, 31, MAX_RESERVE_MIB + 1, u32::MAX] {
            r.reserve_mib = value;
            assert!(r.validate(true).is_err());
        }
        r.reserve_mib = 32;
        for n in [0, 101, u16::MAX] {
            r.keep_recent = Some(n);
            assert!(r.validate(true).is_err());
        }
    }
}

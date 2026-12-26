//! SRT is an immutable scene asset. The scene stores a verified reference
//! and presentation settings. Decoded cues are never sent over control IPC.
use super::media::{Format, MediaFile};
use crate::canvas::Canvas;
use serde::{Deserialize, Serialize};

pub const MAX_BYTES: usize = 1024 * 1024;
const MAX_CUES: usize = 10_000;
pub const MAX_SHIFT: i32 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Placement {
    pub visible: bool,
    /// Nominal font size at a 720 px short canvas edge.
    pub size: u16,
    /// Centre as a percentage of the displayed video height.
    pub centre: u8,
}
impl Default for Placement {
    fn default() -> Self {
        Self {
            visible: true,
            size: 36,
            centre: 84,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subtitles {
    pub file: MediaFile,
    #[serde(default)]
    pub shift_ms: i32,
    #[serde(default)]
    pub landscape: Placement,
    #[serde(default)]
    pub portrait: Placement,
}
impl Subtitles {
    pub fn new(file: MediaFile) -> Self {
        Self {
            file,
            shift_ms: 0,
            landscape: Placement::default(),
            portrait: Placement::default(),
        }
    }
    pub fn placement(&self, canvas: Canvas) -> Placement {
        match canvas {
            Canvas::Landscape => self.landscape,
            Canvas::Portrait => self.portrait,
        }
    }
    pub(super) fn validate(&self) -> Result<(), &'static str> {
        self.file.validate()?;
        if self.file.format != Format::Srt
            || !(-MAX_SHIFT..=MAX_SHIFT).contains(&self.shift_ms)
            || [self.landscape, self.portrait]
                .iter()
                .any(|p| !(16..=80).contains(&p.size) || p.centre > 100)
        {
            return Err("请检查 SRT 字幕文件、时间偏移和横竖屏排版");
        }
        Ok(())
    }
}

pub struct Cue {
    pub start_ms: u32,
    pub end_ms: u32,
    pub text: String,
}
impl Cue {
    /// Align this cue's start with a paused video frame. Never silently
    /// clamp an unreachable cue to an unrelated time.
    pub fn align_shift(&self, sample: u64) -> Option<i32> {
        let delta = (sample / 48) as i64 - i64::from(self.start_ms);
        i32::try_from(delta)
            .ok()
            .filter(|ms| (-MAX_SHIFT..=MAX_SHIFT).contains(ms))
    }
}
pub(super) struct Track {
    pub cues: Vec<Cue>,
    pub supported: std::sync::OnceLock<bool>,
}

fn stamp(raw: &str) -> Option<u32> {
    // Work on bytes to avoid slicing malformed UTF-8 timestamps.
    let s = raw.as_bytes();
    if s.len() != 12 || s[2] != b':' || s[5] != b':' || !matches!(s[8], b',' | b'.') {
        return None;
    }
    let number = |bytes: &[u8]| {
        bytes.iter().try_fold(0u32, |n, &b| {
            b.is_ascii_digit().then(|| 10 * n + u32::from(b - b'0'))
        })
    };
    let h = number(&s[..2])?;
    let m = number(&s[3..5])?;
    let sec = number(&s[6..8])?;
    let ms = number(&s[9..])?;
    (m < 60 && sec < 60).then_some(((h * 60 + m) * 60 + sec) * 1000 + ms)
}
impl Track {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > MAX_BYTES {
            return Err("SRT 字幕不能超过 1 MiB");
        }
        let raw = std::str::from_utf8(bytes).map_err(|_| "请将 SRT 字幕另存为 UTF-8")?;
        let normalized = raw
            .strip_prefix('\u{feff}')
            .unwrap_or(raw)
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let mut lines = normalized.lines().map(str::trim);
        let mut cues = Vec::new();
        let mut last = 0;
        const TIME: &str = "SRT 时间格式应为 00:00:01,000 --> 00:00:03,000";
        while let Some(first) = lines.find(|s| !s.is_empty()) {
            if cues.len() >= MAX_CUES {
                return Err("SRT 字幕不能超过 10000 条");
            }
            let timing = if first.bytes().all(|b| b.is_ascii_digit()) {
                lines.next().ok_or(TIME)?
            } else {
                first
            };
            let (start, end) = timing.split_once("-->").ok_or(TIME)?;
            let start_ms = stamp(start.trim()).ok_or(TIME)?;
            let end_ms = stamp(end.trim()).ok_or(TIME)?;
            if start_ms < last || end_ms <= start_ms {
                return Err("SRT 字幕须按时间排列，不能重叠或倒放");
            }
            let mut body = Vec::new();
            for line in lines.by_ref().take_while(|l| !l.is_empty()) {
                if line.contains("-->") {
                    return Err("请在 SRT 字幕之间保留空行");
                }
                if body.len() >= 3 || line.chars().count() > 96 {
                    return Err("每条字幕最多 3 行，每行最多 96 个字符");
                }
                if line.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                }) {
                    return Err("字幕包含不支持的控制字符");
                }
                body.push(line);
            }
            if body.is_empty() {
                return Err("SRT 字幕正文不能为空");
            }
            cues.push(Cue {
                start_ms,
                end_ms,
                text: body.join("\n"),
            });
            last = end_ms;
        }
        if cues.is_empty() {
            return Err("没有可用的 SRT 字幕");
        }
        Ok(Self {
            cues,
            supported: Default::default(),
        })
    }

    /// Clip-local time at the video block start. Positive shifts delay text.
    pub(super) fn active(&self, sample: u64, shift_ms: i32) -> Option<usize> {
        let ms = u32::try_from((sample / 48) as i64 - i64::from(shift_ms)).ok()?;
        let index = self.cues.partition_point(|c| c.end_ms <= ms);
        self.cues
            .get(index)
            .filter(|c| c.start_ms <= ms)
            .map(|_| index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bom_multiline_gaps_adjacent_edges_and_signed_shifts() {
        let track=Track::parse("\u{feff}1\r\n00:00:00,000 --> 00:00:01,001\r\n橘子\r\nWalk\r\n\r\n00:00:01.001 --> 00:00:01.500\nGo\n\n3\n01:00:00,000 --> 01:01:00,000\nFinish".as_bytes()).unwrap();
        assert_eq!(track.cues[0].text, "橘子\nWalk");
        assert_eq!(track.cues[0].align_shift(48 * 315), Some(315));
        assert_eq!(track.cues[1].align_shift(48 * 900), Some(-101));
        assert_eq!(track.cues[2].align_shift(0), None);
        assert_eq!(track.active(0, 1), None);
        assert_eq!(track.active(48, 1), Some(0));
        assert_eq!(track.active(1001 * 48 - 1, 0), Some(0));
        assert_eq!(track.active(1001 * 48, 0), Some(1));
        assert_eq!(track.active(0, -1001), Some(1));
        assert_eq!(track.active(1500 * 48, 0), None);
        assert_eq!(track.active(3600 * 48000, 0), Some(2));
        assert_eq!(track.active(u64::MAX, -MAX_SHIFT), None);
    }
    #[test]
    fn malformed_tracks_are_never_partially_imported() {
        let valid = "00:00:01,000 --> 00:00:02,000\ntext";
        for bad in [
            "bad",
            "1",
            "00:00:09,999 --> 00:00:09,999\nx",
            "00:60:00,000 --> 01:00:01,000\nx",
            "00:00:01,000 --> 00:00:02,000\n",
            "00:00:02,000 --> 00:00:03,000\na\nb\nc\nd",
            "00:00:02,000 --> 00:00:03,000\nx\0y",
            valid,
            "字幕:01,000 --> 00:00:04,000\nx",
        ] {
            assert!(Track::parse(format!("{valid}\n\n{bad}").as_bytes()).is_err());
        }
        assert!(Track::parse(format!("{valid}\n{valid}").as_bytes()).is_err());
        assert!(Track::parse(&[0xff; 14]).is_err());
        assert!(Track::parse(&vec![0; MAX_BYTES + 1]).is_err());
    }
}

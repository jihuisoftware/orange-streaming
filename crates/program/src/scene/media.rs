//! Portable references to verified local media. File paths are never accepted
//! from a scene, a controller command or a portable package.
use super::{Input, Scene, assets::valid_digest};
use crate::mix::Fader;
pub mod cue;
mod fade;
mod trim;
pub use fade::{Fade, Fades};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};
pub use trim::Trim;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Mp4,
    M4a,
    Mp3,
    Wav,
    /// Sidecar only, never opened by the audio/video decoder.
    Srt,
}
impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::M4a => "m4a",
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
            Self::Srt => "srt",
        }
    }
    pub fn video(self) -> bool {
        self == Self::Mp4
    }
    pub fn from_path(path: &Path) -> Result<Self, &'static str> {
        match path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "mp4" => Ok(Self::Mp4),
            "m4a" => Ok(Self::M4a),
            "mp3" => Ok(Self::Mp3),
            "wav" => Ok(Self::Wav),
            _ => Err("请选择 MP4、M4A、MP3 或 WAV 文件"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaFile {
    pub digest: String,
    pub format: Format,
}
impl MediaFile {
    pub fn validate(&self) -> Result<(), &'static str> {
        valid_digest(&self.digest)
            .then_some(())
            .ok_or("媒体素材标识无效")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sends {
    pub stream: bool,
    pub recording: bool,
    pub monitor: bool,
}
impl Default for Sends {
    fn default() -> Self {
        Self {
            stream: true,
            recording: true,
            monitor: true,
        }
    }
}
impl Sends {
    fn all(&self) -> bool {
        *self == Self::default()
    }
    pub fn destinations(self) -> [bool; 3] {
        [self.stream, self.recording, self.monitor]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    #[serde(default, skip_serializing_if = "Fades::off")]
    pub fades: Fades,
    #[serde(default, skip_serializing_if = "Trim::full")]
    pub trim: Trim,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitles: Option<Box<super::subtitles::Subtitles>>,
    #[serde(default, skip_serializing_if = "Sends::all")]
    pub sends: Sends,
    pub file: MediaFile,
    pub repeat: bool,
    pub hide_at_end: bool,
    pub stretch: bool,
    pub audio: Fader,
}
impl Clip {
    /// Only copies of the same excerpt share progress and deduplicate audio.
    pub fn source_key(&self) -> (&MediaFile, Trim) {
        (&self.file, self.trim)
    }
    pub fn new(file: MediaFile) -> Self {
        Self {
            fades: Fades::default(),
            trim: Trim::default(),
            subtitles: None,
            sends: Sends::default(),
            file,
            repeat: false,
            hide_at_end: true,
            stretch: false,
            audio: Fader::default(),
        }
    }
    pub(super) fn validate(&self) -> Result<(), &'static str> {
        self.file.validate()?;
        self.trim.validate()?;
        self.fades.validate(self.file.format.video())?;
        if self.file.format == Format::Srt {
            return Err("请将 SRT 字幕添加到 MP4 视频图层");
        }
        if let Some(track) = &self.subtitles {
            if !self.file.format.video() {
                return Err("仅 MP4 视频图层可附带字幕");
            }
            track.validate()?;
        }
        if self.audio.percent > 150 {
            return Err("媒体音量不得超过 150%");
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Transport {
    Route { sends: Sends },
    Pause,
    Play,
    Restart,
    Repeat { enabled: bool },
    Volume { fader: Fader },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Playback {
    #[serde(default, skip_serializing_if = "Fades::off")]
    pub fades: Fades,
    #[serde(default, skip_serializing_if = "Trim::full")]
    pub trim: Trim,
    #[serde(default)]
    pub file_duration: u64,
    #[serde(default)]
    pub sends: Option<Sends>,
    pub layer: u32,
    pub format: Format,
    pub peak: u16,
    pub position: u64,
    pub duration: u64,
    pub paused: bool,
    pub finished: bool,
    pub loops: u64,
    pub buffering: bool,
    pub audio: Fader,
    pub repeat: bool,
    pub error: Option<String>,
}

impl Playback {
    /// Available source samples for manual preview, including the in point
    /// but excluding the out point and any padding in the final block.
    pub fn source_range(&self) -> Option<std::ops::Range<u64>> {
        let start = self.trim.start();
        let end = start.checked_add(self.duration)?.min(self.file_duration);
        (start < end).then_some(start..end)
    }
    /// The transport uses elapsed samples within the excerpt. The editor
    /// and subtitle tracks address the original file's presentation clock.
    pub fn source_position(&self) -> u64 {
        self.trim.start().saturating_add(self.position)
    }
}

impl Scene {
    pub fn media_files(&self) -> BTreeSet<&MediaFile> {
        self.clips()
            .flat_map(|(_, c)| {
                std::iter::once(&c.file).chain(c.subtitles.as_ref().map(|s| &s.file))
            })
            .collect()
    }
    pub fn needs_pictures(&self) -> bool {
        self.layers.iter().any(|l| {
            matches!(&l.input, Input::Image { .. } | Input::Slideshow { .. })
                || matches!(&l.input,Input::Media{clip} if clip.subtitles.is_some())
        })
    }
    pub fn clips(&self) -> impl Iterator<Item = (u32, &Clip)> {
        self.layers.iter().filter_map(|l| match &l.input {
            Input::Media { clip } => Some((l.id, clip)),
            _ => None,
        })
    }
}

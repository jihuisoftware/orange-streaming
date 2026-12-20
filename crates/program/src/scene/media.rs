//! Portable references to verified local media. File paths are never accepted
//! from a scene, a controller command or a portable package.
use super::{Input, Scene, assets::valid_digest};
use crate::mix::Fader;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Mp4,
    M4a,
    Mp3,
    Wav,
}
impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::M4a => "m4a",
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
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
    #[serde(default, skip_serializing_if = "Sends::all")]
    pub sends: Sends,
    pub file: MediaFile,
    pub repeat: bool,
    pub hide_at_end: bool,
    pub stretch: bool,
    pub audio: Fader,
}
impl Clip {
    pub fn new(file: MediaFile) -> Self {
        Self {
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

impl Scene {
    pub fn media_files(&self) -> BTreeSet<&MediaFile> {
        self.layers
            .iter()
            .filter_map(|l| match &l.input {
                Input::Media { clip } => Some(&clip.file),
                _ => None,
            })
            .collect()
    }
    pub fn clips(&self) -> impl Iterator<Item = (u32, &Clip)> {
        self.layers.iter().filter_map(|l| match &l.input {
            Input::Media { clip } => Some((l.id, clip)),
            _ => None,
        })
    }
}

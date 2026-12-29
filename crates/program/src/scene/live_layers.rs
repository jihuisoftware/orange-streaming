//! Per-visit picture levels. Each target is a percentage of the authored
//! opacity *after* keyframes and media envelopes, never a visibility grant.
use super::{Canvas, Input, Layer, MAX_LAYERS, capture::Kind};
use serde::{Deserialize, Serialize};

pub mod placement;
#[cfg(test)]
mod tests;
pub const MAX_MS: u16 = 5000;
pub const FULL: u32 = 10_000;
pub const CANVASES: [Canvas; 2] = [Canvas::Landscape, Canvas::Portrait];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Presenter,
    Video,
    Window,
    Display,
    Camera,
    Pattern,
    Timer,
    Colour,
    Image,
    Slideshow,
    Text,
    Ticker,
}
impl Source {
    pub fn for_layer(layer: &Layer) -> Option<Self> {
        if layer.locked {
            return None;
        }
        Some(match &layer.input {
            Input::Avatar { .. } => Self::Presenter,
            Input::Media { clip } if clip.file.format.video() => Self::Video,
            Input::Media { .. } => return None,
            Input::Capture { source, .. } => match source {
                Kind::Window => Self::Window,
                Kind::Display => Self::Display,
                Kind::Camera => Self::Camera,
            },
            Input::Pattern => Self::Pattern,
            Input::Timer { .. } => Self::Timer,
            Input::Solid { .. } => Self::Colour,
            Input::Image { .. } => Self::Image,
            Input::Slideshow { .. } => Self::Slideshow,
            Input::Text { .. } if layer.ticker.is_some() => Self::Ticker,
            Input::Text { .. } => Self::Text,
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Presenter => "虚拟形象",
            Self::Video => "视频",
            Self::Window => "窗口",
            Self::Display => "显示器",
            Self::Camera => "摄像头",
            Self::Pattern => "测试信号",
            Self::Timer => "计时器",
            Self::Colour => "色块",
            Self::Image => "图片",
            Self::Slideshow => "图片轮播",
            Self::Text => "文字",
            Self::Ticker => "滚动文字",
        }
    }
}

/// Values are in hundredths of a percent. Interrupting a fade starts
/// from the exact current sample, rather than the old requested target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fade {
    start: u64,
    from: u32,
    target: u8,
    duration: u64,
}
impl Default for Fade {
    fn default() -> Self {
        Self {
            start: 0,
            from: FULL,
            target: 100,
            duration: 0,
        }
    }
}
impl Fade {
    pub fn target(self) -> u8 {
        self.target
    }
    pub fn retarget(self, now: u64, target: u8, fade_ms: u16) -> Self {
        Self {
            start: now,
            from: self.at(now),
            target: target.min(100),
            duration: u64::from(fade_ms.min(MAX_MS)) * 48,
        }
    }
    pub fn at(self, now: u64) -> u32 {
        let t = now.saturating_sub(self.start);
        let to = u32::from(self.target) * 100;
        if t >= self.duration {
            return to;
        }
        ((u64::from(self.from) * (self.duration - t) + u64::from(to) * t + self.duration / 2)
            / self.duration) as u32
    }
    pub fn reading(self, now: u64, original: u8) -> Level {
        Level {
            original,
            current: self.at(now),
            target: self.target,
            remaining_ms: self
                .duration
                .saturating_sub(now.saturating_sub(self.start))
                .div_ceil(48) as u16,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub layer: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landscape: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portrait: Option<u8>,
}
impl Change {
    pub fn value(self, canvas: Canvas) -> Option<u8> {
        match canvas {
            Canvas::Landscape => self.landscape,
            Canvas::Portrait => self.portrait,
        }
    }
    pub fn set(&mut self, canvas: Canvas, value: u8) {
        match canvas {
            Canvas::Landscape => self.landscape = Some(value),
            Canvas::Portrait => self.portrait = Some(value),
        }
    }
    pub fn valid(self) -> bool {
        self.layer > 0
            && (self.landscape.is_some() || self.portrait.is_some())
            && self.landscape.is_none_or(|v| v <= 100)
            && self.portrait.is_none_or(|v| v <= 100)
    }
    pub fn description(self) -> String {
        let mut label = format!("#{}", self.layer);
        if let Some(n) = self.landscape {
            label.push_str(&format!(" 横屏 {n}%"));
        }
        if let Some(n) = self.portrait {
            label.push_str(&format!(" 竖屏 {n}%"));
        }
        label
    }
}

pub fn valid_batch(changes: &[Change], fade_ms: u16) -> bool {
    (1..=MAX_LAYERS).contains(&changes.len())
        && fade_ms <= MAX_MS
        && changes
            .iter()
            .enumerate()
            .all(|(i, c)| c.valid() && !changes[..i].iter().any(|prev| prev.layer == c.layer))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub version: u64,
    pub gate: u64,
    pub revision: u64,
    pub fade_ms: u16,
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub version: u64,
    pub revision: u64,
    pub sample_48k: u64,
    pub applied: bool,
    pub fade_ms: u16,
    pub changes: Vec<Change>,
}
impl Event {
    pub fn valid(&self) -> bool {
        self.revision > 0 && valid_batch(&self.changes, self.fade_ms)
    }
    pub fn description(&self) -> String {
        let state = if self.applied {
            "已应用"
        } else {
            "已取消"
        };
        let values = self
            .changes
            .iter()
            .map(|c| c.description())
            .collect::<Vec<_>>()
            .join("、");
        format!(
            "场景版本 {} · {state} · {} ms · {values} · {:.3} 秒",
            self.version,
            self.fade_ms,
            self.sample_48k as f64 / 48000.
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Level {
    pub original: u8,
    pub current: u32,
    pub target: u8,
    pub remaining_ms: u16,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub layer: u32,
    pub source: Source,
    pub overlay: bool,
    pub landscape: Option<Level>,
    pub portrait: Option<Level>,
}
impl Row {
    pub fn level(self, canvas: Canvas) -> Option<Level> {
        match canvas {
            Canvas::Landscape => self.landscape,
            Canvas::Portrait => self.portrait,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub revision: u64,
    pub pending: bool,
    pub rows: Vec<Row>,
    pub previous: Vec<Change>,
    pub last: Option<Event>,
}

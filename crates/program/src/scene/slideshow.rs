//! Ordered still images on the per-visit 48 kHz programme clock.
//! A saved show is immutable. The live anchor belongs to one scene visit.
#[cfg(test)]
mod tests;
pub use super::automation::Link;
use super::{Input, Layer, Scene, assets::valid_digest};
use serde::{Deserialize, Serialize};

pub const MAX_SLIDES: usize = 24;
pub const DURATION_MS: std::ops::RangeInclusive<u32> = 500..=600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    #[default]
    Loop,
    Hold,
    Hide,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slide {
    pub digest: String,
    pub duration_ms: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Show {
    pub slides: Vec<Slide>,
    #[serde(default)]
    pub stretch: bool,
    #[serde(default)]
    pub end: End,
    #[serde(default)]
    pub start_paused: bool,
}

impl Show {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(1..=MAX_SLIDES).contains(&self.slides.len())
            || self
                .slides
                .iter()
                .any(|s| !valid_digest(&s.digest) || !DURATION_MS.contains(&s.duration_ms))
        {
            return Err("图片轮播需 1–24 张有效图片，每张 0.5–600 秒");
        }
        Ok(())
    }
    pub fn start_ms(&self, index: usize) -> u32 {
        self.slides
            .iter()
            .take(index)
            .fold(0u32, |n, s| n.saturating_add(s.duration_ms))
    }
    pub fn duration_ms(&self) -> u32 {
        self.start_ms(self.slides.len())
    }
    pub fn initial(&self) -> Anchor {
        Anchor {
            paused: self.start_paused,
            ..Default::default()
        }
    }
    /// Right-open intervals ensure the first frame on a boundary belongs
    /// to the following picture. Never advance by rounded frame durations.
    pub fn at(&self, elapsed: u64) -> Option<Position> {
        let total = u64::from(self.duration_ms()) * 48;
        if total == 0 {
            return None;
        }
        let finished = self.end != End::Loop && elapsed >= total;
        let mut offset = if self.end == End::Loop {
            elapsed % total
        } else {
            elapsed.min(total - 1)
        };
        for (i, s) in self.slides.iter().enumerate() {
            let duration = u64::from(s.duration_ms) * 48;
            if offset < duration {
                return Some(Position {
                    index: i,
                    remaining_ms: if finished {
                        0
                    } else {
                        (duration - offset).div_ceil(48) as u32
                    },
                    finished,
                    hidden: finished && self.end == End::Hide,
                });
            }
            offset -= duration;
        }
        None
    }
}

pub(super) fn valid_end(layer: u32, duration_ms: u32) -> bool {
    layer > 0
        && (*DURATION_MS.start()..=(*DURATION_MS.end() * MAX_SLIDES as u32)).contains(&duration_ms)
}
impl Scene {
    /// Only a visible, finite slideshow can signal its natural end.
    pub fn finite_slideshows(&self) -> impl Iterator<Item = (u32, &Show)> {
        self.layers.iter().filter_map(|layer| {
            let show = layer.slideshow()?;
            (show.end != End::Loop
                && [layer.landscape, layer.portrait]
                    .into_iter()
                    .any(|view| view.visible && view.opacity > 0))
            .then_some((layer.id, show))
        })
    }
}

impl Layer {
    /// Include repeats. Consumers which own storage deduplicate by digest.
    pub fn image_digests(&self) -> impl Iterator<Item = &str> {
        let (single, more) = match &self.input {
            Input::Image { digest, .. } => (Some(digest.as_str()), &[][..]),
            Input::Slideshow { show } => (None, show.slides.as_slice()),
            _ => (None, &[][..]),
        };
        single
            .into_iter()
            .chain(more.iter().map(|s| s.digest.as_str()))
    }
    pub fn slideshow(&self) -> Option<&Show> {
        if let Input::Slideshow { show } = &self.input {
            Some(show)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub index: usize,
    pub remaining_ms: u32,
    pub finished: bool,
    pub hidden: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Anchor {
    since: u64,
    offset: u64,
    pub paused: bool,
}
impl Anchor {
    pub fn remaining(self, now: u64, duration_ms: u32) -> u64 {
        (u64::from(duration_ms) * 48).saturating_sub(self.elapsed(now))
    }
    /// A paused set still has a remaining duration but no firing sample.
    pub fn deadline(self, duration_ms: u32) -> Option<u64> {
        (!self.paused).then(|| {
            self.since
                .saturating_add((u64::from(duration_ms) * 48).saturating_sub(self.offset))
        })
    }
    pub fn elapsed(self, now: u64) -> u64 {
        if self.paused {
            self.offset
        } else {
            self.offset.saturating_add(now.saturating_sub(self.since))
        }
    }
    pub fn change(self, show: &Show, now: u64, action: Action) -> Option<Self> {
        let elapsed = self.elapsed(now);
        let position = show.at(elapsed)?;
        let (offset, paused) = match action {
            Action::Pause if !self.paused && !position.finished => (elapsed, true),
            Action::Resume if self.paused => (elapsed, false),
            Action::Restart => (0, false),
            Action::Jump { page } if (1..=show.slides.len()).contains(&usize::from(page)) => (
                u64::from(show.start_ms(usize::from(page) - 1)) * 48,
                self.paused,
            ),
            _ => return None,
        };
        Some(Self {
            since: now,
            offset,
            paused,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Pause,
    Resume,
    Restart,
    Jump { page: u8 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    #[serde(default, skip_serializing_if = "Link::free")]
    pub link: Link,
    pub version: u64,
    pub gate: u64,
    pub revision: u64,
    pub layer: u32,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    #[serde(default, skip_serializing_if = "Link::free")]
    pub link: Link,
    pub version: u64,
    pub revision: u64,
    pub layer: u32,
    pub action: Action,
    pub applied: bool,
    pub sample_48k: u64,
    pub page: u8,
    pub total: u8,
    pub paused: bool,
}
impl Event {
    pub fn valid(&self) -> bool {
        self.link.valid()
            && self.revision > 0
            && self.layer > 0
            && self.total as usize <= MAX_SLIDES
            && (1..=self.total).contains(&self.page)
            && !matches!(self.action,Action::Jump{page} if !(1..=self.total).contains(&page))
    }
    pub fn description(&self) -> String {
        let action = match self.action {
            Action::Pause => "暂停".into(),
            Action::Resume => "继续".into(),
            Action::Restart => "重播".into(),
            Action::Jump { page } => format!("跳到第 {page} 张"),
        };
        let result = if !self.applied {
            "已取消"
        } else if self.paused {
            "已暂停"
        } else {
            "已应用"
        };
        let link = match self.link {
            Link::Free => "",
            Link::Automatic { .. } => " · 联动自动切场",
            Link::Playlist {
                final_hold: true, ..
            } => " · 联动自动下播",
            Link::Playlist { .. } => " · 联动下一场景",
        };
        format!(
            "场景版本 {} · 图片轮播 #{} · {action} · {result} · 第 {}/{} 张 · {:.3} 秒{link}",
            self.version,
            self.layer,
            self.page,
            self.total,
            self.sample_48k as f64 / 48000.
        )
    }
}

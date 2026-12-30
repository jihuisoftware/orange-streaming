//! Runtime placement is a per-visit transform. It never alters a stored
//! scene, source crop, effect, audio route or keyframe track.
use super::{MAX_LAYERS, MAX_MS, Source};
use crate::{
    canvas::Canvas,
    scene::{
        Rect,
        motion::{self, Interpolation, Key},
    },
};
use serde::{Deserialize, Serialize};

pub mod memory;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Goal {
    Authored {},
    Fixed { bounds: Rect },
}
impl Goal {
    pub fn bounds(self, authored: Rect) -> Rect {
        match self {
            Self::Authored {} => authored,
            Self::Fixed { bounds } => bounds,
        }
    }
    pub fn valid(self) -> bool {
        match self {
            Self::Authored {} => true,
            Self::Fixed { bounds } => bounds.valid(),
        }
    }
    pub fn description(self) -> String {
        match self {
            Self::Authored {} => "跟随原布局".into(),
            Self::Fixed {
                bounds: Rect { x, y, w, h },
            } => format!("({x}, {y}) · {w} × {h}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    from: Rect,
    goal: Goal,
    start: u64,
    duration: u64,
}
impl Move {
    pub fn new(from: Rect, goal: Goal, start: u64, ms: u16) -> Self {
        Self {
            from,
            goal,
            start,
            duration: u64::from(ms.min(MAX_MS)) * 48,
        }
    }
    pub fn goal(self) -> Goal {
        self.goal
    }
    pub fn remaining(self, now: u64) -> u16 {
        self.duration
            .saturating_sub(now.saturating_sub(self.start))
            .div_ceil(48) as u16
    }
    pub fn at(self, now: u64, authored: Rect) -> Rect {
        let to = self.goal.bounds(authored);
        if !to.valid() || !self.from.valid() {
            return authored;
        }
        let elapsed = now.saturating_sub(self.start);
        if elapsed >= self.duration {
            return to;
        }
        // On return the target keeps following the authored clock, so a
        // looping animation rejoins without restarting or jumping at the end.
        motion::interpolate(
            self.from,
            100,
            Key {
                bounds: to,
                at_ms: (self.duration / 48) as u32,
                opacity: 100,
                interpolation: Interpolation::Smooth,
            },
            elapsed,
            self.duration,
        )
        .0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub layer: u32,
    pub canvas: Canvas,
    pub goal: Goal,
}
impl Change {
    pub fn description(self) -> String {
        let view = match self.canvas {
            Canvas::Landscape => "横屏",
            Canvas::Portrait => "竖屏",
        };
        format!("#{} {view} · {}", self.layer, self.goal.description())
    }
}
pub fn valid(changes: &[Change], duration_ms: u16) -> bool {
    duration_ms <= MAX_MS
        && (1..=2 * MAX_LAYERS).contains(&changes.len())
        && changes.iter().enumerate().all(|(i, c)| {
            c.layer > 0
                && c.goal.valid()
                && !changes[..i]
                    .iter()
                    .any(|p| p.layer == c.layer && p.canvas == c.canvas)
        })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub version: u64,
    pub gate: u64,
    pub revision: u64,
    pub mix_revision: u64,
    /// Optional live multipliers committed with this move. Absent on
    /// position-only commands, including those from older desks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<super::Change>,
    pub duration_ms: u16,
    pub changes: Vec<Change>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub version: u64,
    pub revision: u64,
    pub sample_48k: u64,
    pub applied: bool,
    pub duration_ms: u16,
    pub changes: Vec<Change>,
}
impl Event {
    pub fn valid(&self) -> bool {
        self.revision > 0 && valid(&self.changes, self.duration_ms)
    }
    pub fn description(&self) -> String {
        let state = if self.applied {
            "已应用"
        } else {
            "已取消"
        };
        let list = self
            .changes
            .iter()
            .map(|c| c.description())
            .collect::<Vec<_>>()
            .join("、");
        format!(
            "场景版本 {} · {state} · {} ms · {list} · {:.3} 秒",
            self.version,
            self.duration_ms,
            self.sample_48k as f64 / 48000.
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub layer: u32,
    pub canvas: Canvas,
    pub source: Source,
    pub overlay: bool,
    pub animated: bool,
    pub authored: Rect,
    pub current: Rect,
    pub target: Goal,
    pub remaining_ms: u16,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub revision: u64,
    pub mix_revision: u64,
    pub pending: bool,
    pub views: Vec<View>,
    pub previous: Vec<Change>,
    pub last: Option<Event>,
}

impl Status {
    pub fn valid(&self) -> bool {
        self.views.len() <= 2 * MAX_LAYERS
            && self.views.iter().enumerate().all(|(i, v)| {
                v.layer > 0
                    && v.authored.valid()
                    && v.current.valid()
                    && v.target.valid()
                    && v.remaining_ms <= MAX_MS
                    && !self.views[..i]
                        .iter()
                        .any(|p| p.layer == v.layer && p.canvas == v.canvas)
            })
            && (self.previous.is_empty() || valid(&self.previous, 0))
            && self.last.as_ref().is_none_or(Event::valid)
    }
}

//! Portable, scene-relative motion. Each canvas has its own track.
//! All positions are in thousandths, independent of the encoder profile.
#[cfg(test)]
mod tests;
use super::{Canvas, Rect};
use serde::{Deserialize, Serialize};

pub const MAX_KEYS: usize = 16;
pub const MAX_MS: u32 = 600_000;
pub const MIN_STEP_MS: u32 = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interpolation {
    Linear,
    #[default]
    Smooth,
    Hold,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    #[default]
    Once,
    Loop,
    PingPong,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    pub at_ms: u32,
    pub bounds: Rect,
    /// Percentage of the layout opacity. Hidden sources stay hidden.
    pub opacity: u8,
    #[serde(default)]
    pub interpolation: Interpolation,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub start_opacity: u8,
    #[serde(default)]
    pub repeat: Repeat,
    pub keys: Vec<Key>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tracks {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub landscape: Option<Box<Track>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portrait: Option<Box<Track>>,
}

impl Tracks {
    pub fn empty(&self) -> bool {
        self.landscape.is_none() && self.portrait.is_none()
    }
    pub fn get(&self, canvas: Canvas) -> Option<&Track> {
        match canvas {
            Canvas::Landscape => self.landscape.as_deref(),
            Canvas::Portrait => self.portrait.as_deref(),
        }
    }
    pub fn slot(&mut self, canvas: Canvas) -> &mut Option<Box<Track>> {
        match canvas {
            Canvas::Landscape => &mut self.landscape,
            Canvas::Portrait => &mut self.portrait,
        }
    }

    pub(super) fn validate(&self) -> Result<(), &'static str> {
        for track in [self.landscape.as_deref(), self.portrait.as_deref()]
            .into_iter()
            .flatten()
        {
            if track.start_opacity > 100 || !(1..=MAX_KEYS).contains(&track.keys.len()) {
                return Err("每个画幅需要 1–16 个关键帧，起始不透明度应为 0–100%");
            }
            let mut previous = 0;
            for key in &track.keys {
                if key.at_ms < previous + MIN_STEP_MS || key.at_ms > MAX_MS {
                    return Err("关键帧需按时间排列，间隔至少 40 毫秒，最晚为 10 分钟");
                }
                if key.opacity > 100 || !key.bounds.valid() {
                    return Err("关键帧位置、尺寸或不透明度超出范围");
                }
                previous = key.at_ms;
            }
        }
        Ok(())
    }
}

/// Timelines are independent from the absolute test-pattern clock.
/// Inspecting an endpoint in the editor must not wrap to the first frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clock {
    Running(u64),
    Inspect(u64),
}

impl Track {
    pub fn duration_ms(&self) -> u32 {
        self.keys.last().map_or(0, |key| key.at_ms)
    }

    /// Sample on the 48 kHz scene clock. The return value includes the
    /// interpolated opacity multiplier in basis points. The first bounds
    /// always come from the current layout, so ordinary edits move the start.
    pub fn at(&self, base: Rect, clock: Clock) -> (Rect, u32) {
        let duration = u64::from(self.duration_ms()) * 48;
        if duration == 0 {
            return (base, 10_000);
        }
        let t = match (clock, self.repeat) {
            (Clock::Inspect(samples), _) | (Clock::Running(samples), Repeat::Once) => {
                samples.min(duration)
            }
            (Clock::Running(samples), Repeat::Loop) => samples % duration,
            (Clock::Running(samples), Repeat::PingPong) => {
                duration - (samples % (2 * duration)).abs_diff(duration)
            }
        };
        let end = self.keys.partition_point(|k| u64::from(k.at_ms) * 48 <= t);
        let (start, from, opacity) = if end == 0 {
            (0, base, self.start_opacity)
        } else {
            let key = self.keys[end - 1];
            (u64::from(key.at_ms) * 48, key.bounds, key.opacity)
        };
        let Some(next) = self.keys.get(end) else {
            return (from, u32::from(opacity) * 100);
        };
        let until = u64::from(next.at_ms) * 48;
        if !from.valid() || !next.bounds.valid() || !(start..until).contains(&t) {
            return (base, 10_000);
        }
        interpolate(from, opacity, *next, t - start, until - start)
    }
}

/// Both authored keyframes and live changes round opposite edges together.
pub(super) fn interpolate(
    from: Rect,
    opacity: u8,
    next: Key,
    elapsed: u64,
    span: u64,
) -> (Rect, u32) {
    const ONE: u64 = 1_000_000;
    let progress = elapsed * ONE / span;
    let weight = match next.interpolation {
        Interpolation::Hold => 0,
        Interpolation::Linear => progress,
        Interpolation::Smooth => progress * progress * (3 * ONE - 2 * progress) / (ONE * ONE),
    };
    let lerp = |a: u16, b: u16| {
        ((u64::from(a) * (ONE - weight) + u64::from(b) * weight + ONE / 2) / ONE) as u16
    };
    let to = next.bounds;
    // Interpolate opposite edges so two rounded values cannot place
    // the rectangle one unit beyond the canvas.
    let x = lerp(from.x, to.x);
    let y = lerp(from.y, to.y);
    let bounds = Rect {
        x,
        y,
        w: lerp(from.x + from.w, to.x + to.w) - x,
        h: lerp(from.y + from.h, to.y + to.h) - y,
    };
    (
        bounds,
        u32::from(lerp(
            u16::from(opacity) * 100,
            u16::from(next.opacity) * 100,
        )),
    )
}

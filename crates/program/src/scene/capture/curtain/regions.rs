//! Session output coordinates, independent of capture sources or scene layers.
use crate::{
    canvas::Canvas,
    scene::{Rect, SCALE},
    video::Resolution,
};
use serde::{Deserialize, Serialize};

pub const LIMIT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Add {
        canvas: Canvas,
        both: bool,
        rect: Rect,
    },
    Remove {
        canvas: Canvas,
        rect: Rect,
    },
}

impl Change {
    pub fn supported(self, outputs: &[Canvas]) -> bool {
        match self {
            Self::Add { both: true, .. } => {
                outputs.contains(&Canvas::Landscape) && outputs.contains(&Canvas::Portrait)
            }
            Self::Add { canvas, .. } | Self::Remove { canvas, .. } => outputs.contains(&canvas),
        }
    }
}

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Masks {
    landscape: Vec<Rect>,
    portrait: Vec<Rect>,
}

impl Masks {
    pub fn rows(&self, canvas: Canvas) -> &[Rect] {
        match canvas {
            Canvas::Landscape => &self.landscape,
            Canvas::Portrait => &self.portrait,
        }
    }
    fn rows_mut(&mut self, canvas: Canvas) -> &mut Vec<Rect> {
        match canvas {
            Canvas::Landscape => &mut self.landscape,
            Canvas::Portrait => &mut self.portrait,
        }
    }
    pub fn valid(&self) -> bool {
        [&self.landscape, &self.portrait].into_iter().all(|rows| {
            rows.len() <= LIMIT
                && rows
                    .iter()
                    .enumerate()
                    .all(|(i, r)| r.valid() && !rows[..i].contains(r))
        })
    }
    pub fn accepts(&self, change: Change) -> bool {
        match change {
            Change::Add { canvas, both, rect } => {
                rect.valid()
                    && [Canvas::Landscape, Canvas::Portrait]
                        .into_iter()
                        .filter(|c| both || *c == canvas)
                        .all(|c| self.rows(c).len() < LIMIT && !self.rows(c).contains(&rect))
            }
            Change::Remove { canvas, rect } => self.rows(canvas).contains(&rect),
        }
    }
    /// Validate all affected outputs before changing either one.
    pub fn apply(&mut self, change: Change) -> bool {
        if !self.valid() || !self.accepts(change) {
            return false;
        }
        match change {
            Change::Add { canvas, both, rect } => {
                for side in [Canvas::Landscape, Canvas::Portrait] {
                    if both || side == canvas {
                        self.rows_mut(side).push(rect);
                    }
                }
            }
            Change::Remove { canvas, rect } => self.rows_mut(canvas).retain(|r| *r != rect),
        }
        true
    }
    /// Cover all intersecting pixels. Round outward to full 4:2:0 chroma
    /// cells so the adjacent uncovered region cannot share a sample.
    pub fn paint(
        &self,
        canvas: Canvas,
        resolution: Resolution,
        pixels: &mut [u8],
    ) -> Result<(), &'static str> {
        let masks = self.rows(canvas);
        if masks.is_empty() {
            return Ok(());
        }
        let (w, h) = resolution.size(canvas);
        if pixels.len() != w as usize * h as usize * 4 || !self.valid() {
            return Err("invalid programme mask surface");
        }
        let span = |a: u16, d: u16, n: u32| {
            let s = u32::from(SCALE) * 2;
            let first = u32::from(a) * n / s;
            let end = (u32::from(a + d) * n).div_ceil(s);
            (first as usize * 2)..(end as usize * 2)
        };
        let pixels = pixels.as_chunks_mut::<4>().0;
        for r in masks {
            let x = span(r.x, r.w, w);
            for y in span(r.y, r.h, h) {
                let base = y * w as usize;
                pixels[base + x.start..base + x.end].fill([0, 0, 0, 255]);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub sample_48k: u64,
    pub revision: u64,
    pub landscape: usize,
    pub portrait: usize,
}
impl Event {
    pub fn valid(self) -> bool {
        self.revision > 0 && self.landscape <= LIMIT && self.portrait <= LIMIT
    }
    pub fn description(self) -> String {
        format!(
            "横屏 {} 处 · 竖屏 {} 处 · {} ms",
            self.landscape,
            self.portrait,
            self.sample_48k / 48
        )
    }
}
#[cfg(test)]
mod tests;

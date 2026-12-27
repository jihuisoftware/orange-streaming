//! Rectangular exclusions in the original source axes. One scene may
//! present the same source in several layouts, crops or time ranges.
#[cfg(test)]
mod tests;
use super::{Input, Layer, Rect, SCALE, Scene, effects::Rotation};

pub const MAX_MASKS: usize = 8;

impl Layer {
    pub fn supports_masks(&self) -> bool {
        match &self.input {
            Input::Capture { .. } | Input::Image { .. } | Input::Slideshow { .. } => true,
            Input::Media { clip } => clip.file.format.video(),
            _ => false,
        }
    }

    pub(super) fn validate_masks(&self) -> Result<(), &'static str> {
        if self.masks.is_empty() {
            return Ok(());
        }
        if !self.supports_masks() {
            return Err("只有采集、图片和视频图层支持局部遮挡");
        }
        if self.masks.len() > MAX_MASKS || self.masks.iter().any(|r| !r.valid()) {
            return Err("每层最多 8 个遮挡区域，位置和尺寸必须在来源范围内");
        }
        Ok(())
    }

    fn shares_source(&self, other: &Layer) -> bool {
        match (&self.input, &other.input) {
            (Input::Image { .. } | Input::Slideshow { .. }, _) => self
                .image_digests()
                .any(|a| other.image_digests().any(|b| a == b)),
            (Input::Media { clip: a }, Input::Media { clip: b }) => a.file == b.file,
            (
                Input::Capture {
                    target: Some(a), ..
                },
                Input::Capture {
                    target: Some(b), ..
                },
            ) => self.needs_capture() && other.needs_capture() && a.same_source(b),
            _ => false,
        }
    }
}

impl Scene {
    /// Captures are matched only while bound. A hidden acquisition layer
    /// has no binding on a worker, even when the editor remembers one.
    pub fn masks_for(&self, layer: &Layer) -> Vec<Rect> {
        let mut all = layer.masks.clone();
        for other in &self.layers {
            if other.id != layer.id && !other.masks.is_empty() && layer.shares_source(other) {
                for r in &other.masks {
                    if !all.contains(r) {
                        all.push(*r);
                    }
                }
            }
        }
        all
    }
    /// An exclusion authored on a slideshow covers every page. Inherited
    /// exclusions apply only on pages referencing that same original.
    pub(super) fn page_masks(&self, layer: &Layer, digest: &str) -> Vec<Rect> {
        let mut all = layer.masks.clone();
        for other in &self.layers {
            if other.id != layer.id
                && !other.masks.is_empty()
                && other.image_digests().any(|d| d == digest)
            {
                for &r in &other.masks {
                    if !all.contains(&r) {
                        all.push(r)
                    }
                }
            }
        }
        all
    }
    pub fn mask_count(&self) -> usize {
        self.layers.iter().map(|l| l.masks.len()).sum()
    }
}

/// Geometry of a sampled bitmap, in preview pixels. No raw pixels pass
/// through this interface. Letterboxing has already been removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
    pub source: [usize; 2],
    pub(super) crop: Rect,
    pub(super) rotation: Rotation,
    pub(super) mirror: bool,
    pub(super) flip: bool,
}

impl View {
    /// Convert a half-open box on the canvas back to source thousandths.
    /// Round outwards and expand small selections to the minimum extent.
    pub fn selection(&self, [left, top, right, bottom]: [usize; 4]) -> Option<Rect> {
        let axis = |lo: usize,
                    hi: usize,
                    offset: usize,
                    n: usize,
                    reverse: bool,
                    start: u16,
                    length: u16| {
            let a = lo.saturating_sub(offset).min(n);
            let b = hi.saturating_sub(offset).min(n);
            if a >= b {
                return None;
            }
            let (a, b) = if reverse { (n - b, n - a) } else { (a, b) };
            let x = start + (a * usize::from(length) / n) as u16;
            let end = start + (b * usize::from(length)).div_ceil(n) as u16;
            let size = (end - x).max(10);
            Some((x.min(SCALE - size), size))
        };
        let c = self.crop;
        let swap = self.rotation.swaps();
        let ((cx, cw), (cy, ch)) = if swap {
            ((c.y, c.h), (c.x, c.w))
        } else {
            ((c.x, c.w), (c.y, c.h))
        };
        let horizontal = axis(
            left,
            right,
            self.left,
            self.width,
            self.mirror ^ matches!(self.rotation, Rotation::Right | Rotation::Half),
            cx,
            cw,
        )?;
        let vertical = axis(
            top,
            bottom,
            self.top,
            self.height,
            self.flip ^ matches!(self.rotation, Rotation::Left | Rotation::Half),
            cy,
            ch,
        )?;
        let ((x, w), (y, h)) = if swap {
            (vertical, horizontal)
        } else {
            (horizontal, vertical)
        };
        Some(Rect { x, y, w, h })
    }
}

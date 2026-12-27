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

    fn receives_masks_from(&self, other: &Layer) -> bool {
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
            ) => other.needs_capture() && a.same_source(b),
            _ => false,
        }
    }
}

impl Scene {
    /// Captures are matched only while bound. A hidden acquisition layer
    /// has no binding on a worker, even when the editor remembers one.
    pub fn masks_for(&self, layer: &Layer) -> Vec<Rect> {
        if matches!(layer.input, Input::Capture { .. }) && !layer.needs_capture() {
            return layer.masks.clone();
        }
        self.masks_when_visible(layer)
    }
    /// A hidden capture copied to a different scene may later be shown
    /// without the original visible peers. Preserve their exclusions too.
    pub(super) fn masks_when_visible(&self, layer: &Layer) -> Vec<Rect> {
        let mut all = layer.masks.clone();
        for other in &self.layers {
            if other.id != layer.id && !other.masks.is_empty() && layer.receives_masks_from(other) {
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

enum Projection {
    Mask,
    Crop,
}

impl View {
    /// Convert a half-open box on the canvas back to source thousandths.
    /// Round masks outwards and expand small selections to the minimum extent.
    pub fn selection(&self, [left, top, right, bottom]: [usize; 4]) -> Option<Rect> {
        self.project(
            [
                left.saturating_sub(self.left),
                top.saturating_sub(self.top),
                right.saturating_sub(self.left),
                bottom.saturating_sub(self.top),
            ],
            [self.width, self.height],
            Projection::Mask,
        )
    }

    /// The editor can pick between preview pixels. Express the window in
    /// thousandths of this fitted view, keeping precision on small insets.
    /// Never enlarge a tiny crop beyond the selected part of the source.
    pub fn source_crop(&self, window: Rect) -> Option<Rect> {
        if !window.valid() || self.width == 0 || self.height == 0 || self.source.contains(&0) {
            return None;
        }
        self.project(
            [
                window.x.into(),
                window.y.into(),
                (window.x + window.w).into(),
                (window.y + window.h).into(),
            ],
            [SCALE as usize; 2],
            Projection::Crop,
        )
    }

    /// Largest centred window with the requested aspect in actual source
    /// pixels after rotation. Preview stretch and letterboxing do not change it.
    pub fn centred_window(&self, [width, height]: [u32; 2]) -> Option<Rect> {
        if width == 0 || height == 0 || self.source.contains(&0) {
            return None;
        }
        let [mut w, mut h] = [
            self.source[0] as f64 * f64::from(self.crop.w),
            self.source[1] as f64 * f64::from(self.crop.h),
        ];
        if self.rotation.swaps() {
            std::mem::swap(&mut w, &mut h);
        }
        let scale = (f64::from(width) * h) / (f64::from(height) * w);
        let (w, h) = if scale >= 1. {
            (SCALE, (f64::from(SCALE) / scale).round() as u16)
        } else {
            ((f64::from(SCALE) * scale).round() as u16, SCALE)
        };
        let window = Rect {
            x: (SCALE - w) / 2,
            y: (SCALE - h) / 2,
            w,
            h,
        };
        self.source_crop(window).map(|_| window)
    }

    fn project(
        &self,
        [left, top, right, bottom]: [usize; 4],
        [width, height]: [usize; 2],
        mode: Projection,
    ) -> Option<Rect> {
        let axis = |lo: usize, hi: usize, n: usize, reverse: bool, start: u16, length: u16| {
            let (a, b) = (lo.min(n), hi.min(n));
            if a >= b {
                return None;
            }
            let (a, b) = if reverse { (n - b, n - a) } else { (a, b) };
            let (a, b) = (a * usize::from(length), b * usize::from(length));
            match mode {
                Projection::Mask => {
                    let x = start + (a / n) as u16;
                    let end = start + b.div_ceil(n) as u16;
                    let size = (end - x).max(10);
                    Some((x.min(SCALE - size), size))
                }
                Projection::Crop => {
                    let nearest = |edge: usize| ((edge + n / 2) / n) as u16;
                    let x = nearest(a);
                    let size = nearest(b) - x;
                    (size >= 10).then_some((start + x, size))
                }
            }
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
            width,
            self.mirror ^ matches!(self.rotation, Rotation::Right | Rotation::Half),
            cx,
            cw,
        )?;
        let vertical = axis(
            top,
            bottom,
            height,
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

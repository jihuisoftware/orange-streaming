//! Soft, alpha-only layer shadows in display coordinates. Blurring a
//! silhouette rather than the canvas keeps other layers and private RGB
//! out of the shadow. One scratch buffer serves the whole compositor.
use super::{Draw, Surface, blend};
use crate::scene::effects::Shadow;
use std::ops::Range;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Scratch {
    horizontal: Vec<u8>,
    sums: Vec<u32>,
}

pub(super) struct Mask {
    style: Shadow,
    dirty: bool,
    width: usize,
    height: usize,
    left: isize,
    top: isize,
    pixels: Vec<u8>,
}

impl Mask {
    pub fn new(style: Shadow) -> Box<Self> {
        Box::new(Self {
            style,
            dirty: true,
            width: 0,
            height: 0,
            left: 0,
            top: 0,
            pixels: vec![],
        })
    }

    fn span(&self, y: usize) -> Option<Range<usize>> {
        let row = y as isize - self.top;
        if row < 0 || row >= self.height as isize {
            return None;
        }
        Some(self.left.max(0) as usize..(self.left + self.width as isize).max(0) as usize)
    }

    pub fn paint(&self, row: &mut [[u8; 4]], y: usize, area: Range<usize>, opacity: u32) {
        let Some(range) = self.span(y) else {
            return;
        };
        let start = range.start.max(area.start);
        let end = range.end.min(area.end);
        if start >= end {
            return;
        }
        let index =
            (y as isize - self.top) as usize * self.width + (start as isize - self.left) as usize;
        let strength = (opacity * u32::from(self.style.opacity) + 50) / 100;
        let [r, g, b] = self.style.rgb;
        for (dst, &alpha) in row[start..end].iter_mut().zip(&self.pixels[index..]) {
            if alpha != 0 {
                blend(dst, [r, g, b, alpha], strength);
            }
        }
    }

    fn update(
        &mut self,
        layer: &Draw,
        pattern: &[[u8; 4]],
        width: usize,
        work: &mut Scratch,
    ) -> bool {
        let w = layer.columns.len();
        let h = layer.rows.len();
        let short = w.min(h);
        let units = |n: i16| (n as f64 * short as f64 / 1000.).round() as isize;
        let pad = units(i16::from(self.style.softness)) as usize;
        self.left = layer.left as isize + units(self.style.x) - pad as isize;
        self.top = layer.top as isize + units(self.style.y) - pad as isize;
        let stride = w + pad * 2;
        let height = h + pad * 2;
        if !self.dirty
            && self.width == stride
            && self.height == height
            && !(matches!(layer.surface, Surface::Bars) && layer.effects.key.is_some())
        {
            return false;
        }
        self.dirty = false;
        self.width = stride;
        self.height = height;
        self.pixels.clear();
        if short == 0 || layer.live.is_some() && matches!(layer.surface, Surface::Colour(_)) {
            self.height = 0;
            return true;
        }
        self.pixels.resize(stride * height, 0);
        for dy in 0..h {
            let start = (dy + pad) * stride + pad;
            let dest = &mut self.pixels[start..start + w];
            let src = layer.source_line(pattern, width, dy);
            let blocked = layer.coverage.as_ref().and_then(|m| m.line(dy));
            if blocked.is_none() && layer.effects.key.is_none() && layer.mask.is_empty() {
                if matches!(layer.surface, Surface::Colour(_) | Surface::Bars) {
                    dest.fill(255);
                } else {
                    for (out, &x) in dest.iter_mut().zip(&layer.columns) {
                        *out = src[x][3];
                    }
                }
            } else {
                for (dx, out) in dest.iter_mut().enumerate() {
                    *out = layer.styled(src, blocked, dx, dy)[3];
                }
            }
        }
        // The two radii together determine the exact extent beyond each edge.
        // Keep the padding until after the blur, even at a canvas boundary.
        for radius in [pad.div_ceil(2), pad / 2] {
            if radius > 0 {
                work.blur(&mut self.pixels, stride, radius);
            }
        }
        true
    }
}

impl Draw {
    pub(super) fn invalidate_shadow(&mut self) {
        if let Some(shadow) = self.shadow.as_mut() {
            shadow.dirty = true;
        }
    }
    pub(super) fn refresh_shadow(&mut self, pattern: &[[u8; 4]], width: usize, work: &mut Scratch) {
        if self.opacity == 0 {
            return;
        }
        if let Some(mut mask) = self.shadow.take() {
            self.dirty |= mask.update(self, pattern, width, work);
            self.shadow = Some(mask);
        }
    }

    /// Both incremental repaint and clean recording must include the halo
    /// on scanlines outside the original bounds, even on a fade to zero.
    pub(super) fn extend_span(&self, y: usize, width: usize, lo: &mut usize, hi: &mut usize) {
        if (self.top..self.top + self.rows.len()).contains(&y) {
            *lo = (*lo).min(self.left);
            *hi = (*hi).max(self.left + self.columns.len());
        }
        if let Some(range) = self.shadow.as_ref().and_then(|s| s.span(y)) {
            *lo = (*lo).min(range.start);
            *hi = (*hi).max(range.end.min(width));
        }
    }
}

impl Scratch {
    /// Separable box filter with transparent pixels outside the mask.
    /// Column sums keep both passes sequential and independent of radius.
    fn blur(&mut self, mask: &mut [u8], w: usize, r: usize) {
        let window = r * 2 + 1;
        let h = mask.len() / w;
        self.horizontal.resize(mask.len(), 0);
        self.sums.clear();
        self.sums.resize(w, 0);
        // The largest radius is 81 at 1080p. The reciprocal is rounded up
        // by less than 2^-32, too little to move a rounded 8-bit mean.
        let scale = (1u64 << 32).div_ceil(window as u64);
        let mean = |sum: u32| (((u64::from(sum) + r as u64) * scale) >> 32) as u8;
        for (src, dst) in mask
            .chunks_exact(w)
            .zip(self.horizontal.chunks_exact_mut(w))
        {
            let mut sum = src[..r].iter().map(|v| u32::from(*v)).sum::<u32>();
            for (x, out) in dst.iter_mut().enumerate() {
                if x + r < w {
                    sum += u32::from(src[x + r]);
                }
                if x > r {
                    sum -= u32::from(src[x - r - 1]);
                }
                *out = mean(sum);
            }
        }
        for y in 0..h + r {
            if y < h {
                let line = &self.horizontal[y * w..(y + 1) * w];
                for (v, &a) in self.sums.iter_mut().zip(line) {
                    *v += u32::from(a);
                }
            }
            if y >= window {
                let start = (y - window) * w;
                for (v, &a) in self.sums.iter_mut().zip(&self.horizontal[start..start + w]) {
                    *v -= u32::from(a);
                }
            }
            if y >= r {
                let start = (y - r) * w;
                for (dst, &v) in mask[start..start + w].iter_mut().zip(&self.sums) {
                    *dst = mean(v);
                }
            }
        }
    }
}

//! One scene slides over the other. Only the lower image receives a
//! contact shadow. The upper layer is moved without resampling or scaling.
use super::{Effect, distance};

struct Slide {
    positive: bool,
    cover: bool,
    // Fixed-point RGB gains, nearest shadow pixel first. One ramp per frame.
    gains: [u16; 96],
    radius: usize,
}

impl Slide {
    fn new(effect: Effect, short_edge: usize, moved: usize, rest: usize) -> Self {
        use Effect::*;
        let positive = matches!(effect, CoverRight | CoverDown | RevealRight | RevealDown);
        let cover = matches!(effect, CoverRight | CoverLeft | CoverUp | CoverDown);
        let mut gains = [256; 96];
        let radius = (short_edge / 24).min(gains.len());
        // Let the shadow grow in and recede as the sheet enters and leaves.
        // A quadratic falloff keeps the outer end of the ramp smooth.
        if radius > 0 {
            let depth = 56 * moved.min(rest).min(radius);
            let divisor = radius.pow(3);
            for (d, gain) in gains[..radius].iter_mut().enumerate() {
                *gain -= ((depth * (radius - d).pow(2) + divisor / 2) / divisor) as u16;
            }
        }
        Self {
            positive,
            cover,
            gains,
            radius,
        }
    }

    // For a horizontal slide a unit is a pixel. For vertical motion it is
    // a scanline, so the entire visible sheet can be moved in one operation.
    fn compose(&self, old: &[u8], new: &mut [u8], moved: usize, unit: usize) {
        let offset = moved * unit;
        let rest = new.len() - offset;
        let under = match (self.cover, self.positive) {
            (true, true) => {
                new.copy_within(rest.., 0);
                new[offset..].copy_from_slice(&old[offset..]);
                &mut new[offset..]
            }
            (true, false) => {
                new.copy_within(..offset, rest);
                new[..rest].copy_from_slice(&old[..rest]);
                &mut new[..rest]
            }
            (false, true) => {
                new[offset..].copy_from_slice(&old[..rest]);
                &mut new[..offset]
            }
            (false, false) => {
                new[..rest].copy_from_slice(&old[offset..]);
                &mut new[rest..]
            }
        };
        let count = self.radius.min(under.len() / unit);
        let from_left = self.positive == self.cover;
        for (d, &gain) in self.gains[..count].iter().enumerate() {
            let start = if from_left {
                d * unit
            } else {
                under.len() - (d + 1) * unit
            };
            for pixel in under[start..start + unit].as_chunks_mut::<4>().0 {
                for c in &mut pixel[..3] {
                    *c = ((u16::from(*c) * gain + 128) >> 8) as u8;
                }
            }
        }
    }
}

pub(super) fn paint(effect: Effect, amount: u64, width: usize, old: &[u8], new: &mut [u8]) {
    let stride = width * 4;
    let height = new.len() / stride;
    let horizontal = matches!(
        effect,
        Effect::CoverLeft | Effect::CoverRight | Effect::RevealLeft | Effect::RevealRight
    );
    let span = if horizontal { width } else { height };
    let moved = distance(span, amount);
    if moved == 0 {
        new.copy_from_slice(old);
        return;
    }
    if moved == span {
        return;
    }
    let slide = Slide::new(effect, width.min(height), moved, span - moved);
    if horizontal {
        for (a, b) in old.chunks_exact(stride).zip(new.chunks_exact_mut(stride)) {
            slide.compose(a, b, moved, 4);
        }
    } else {
        slide.compose(old, new, moved, stride);
    }
}

#[cfg(test)]
mod tests;

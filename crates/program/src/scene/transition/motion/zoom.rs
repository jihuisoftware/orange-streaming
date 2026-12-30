//! Scale one opaque composition from or into a lower corner. The other
//! composition stays live at its original size. Both use the same clock.
use super::{Effect, SCALE, distance};

#[derive(Clone, Copy)]
struct Tap {
    a: usize,
    b: usize,
    weight: u32,
}

// Pixel centres measured from the fixed edge. Contraction guarantees
// a >= dst and b >= a. Visiting destinations from the anchor outwards
// means an in-place resize cannot overwrite a future source sample.
fn tap(dst: usize, input: usize, output: usize, reverse: bool) -> Tap {
    let centre = ((2 * dst + 1) * input - output) * 128;
    let coord = (centre + output / 2) / output;
    let a = coord >> 8;
    let b = (a + 1).min(input - 1);
    let index = |x| if reverse { input - 1 - x } else { x };
    Tap {
        a: index(a),
        b: index(b),
        weight: (coord & 255) as u32,
    }
}

// Interpolate two channels per multiply with independent 16-bit lanes.
#[inline]
fn lerp(a: [u8; 4], b: [u8; 4], w: u32) -> [u8; 4] {
    let a = u32::from_le_bytes(a);
    let b = u32::from_le_bytes(b);
    const PAIR: u32 = 0x00ff00ff;
    let blend =
        |x: u32, y: u32| (((x & PAIR) * (256 - w) + (y & PAIR) * w + 0x00800080) >> 8) & PAIR;
    (blend(a, b) | (blend(a >> 8, b >> 8) << 8)).to_le_bytes()
}

pub(super) fn paint(effect: Effect, amount: u64, width: usize, old: &[u8], next: &mut [u8]) {
    use Effect::*;
    let grow = matches!(effect, GrowBottomLeft | GrowBottomRight);
    let right = matches!(effect, GrowBottomRight | ShrinkBottomRight);
    let scale = if grow { amount } else { SCALE - amount };
    let height = next.len() / 4 / width;
    let w = distance(width, scale);
    let h = distance(height, scale);
    if w == 0 || h == 0 {
        if grow {
            next.copy_from_slice(old);
        }
        return;
    }
    if w == width && h == height {
        if !grow {
            next.copy_from_slice(old);
        }
        return;
    }
    let old = old.as_chunks::<4>().0;
    let next = next.as_chunks_mut::<4>().0;
    let columns: Vec<_> = (0..w).map(|x| tap(x, width, w, right)).collect();
    for y in 0..h {
        let rows = tap(y, height, h, true);
        let dst = (height - 1 - y) * width;
        for (x, col) in columns.iter().enumerate() {
            let src = if grow { &*next } else { old };
            let row = |r: usize| lerp(src[r * width + col.a], src[r * width + col.b], col.weight);
            let pixel = lerp(row(rows.a), row(rows.b), rows.weight);
            next[dst + if right { width - 1 - x } else { x }] = pixel;
        }
    }
    // Only now can the rest of the incoming buffer be replaced. Even
    // pixels far outside the tile were inputs to the reduction above.
    let left = if right { width - w } else { 0 };
    let top = height - h;
    if grow {
        let start = top * width;
        next[..start].copy_from_slice(&old[..start]);
        for (dst, src) in next[start..]
            .chunks_exact_mut(width)
            .zip(old[start..].chunks_exact(width))
        {
            if right {
                dst[..left].copy_from_slice(&src[..left]);
            } else {
                dst[w..].copy_from_slice(&src[w..]);
            }
        }
    }

    // Fade a narrow contact shadow at both endpoints. Walk just the two
    // exposed strips, rounding the outer corner by its squared distance.
    let radius = (width.min(height) / 40).min(48);
    if radius == 0 {
        return;
    }
    let opacity = (64 * 4 * scale * (SCALE - scale) / (SCALE * SCALE)) as u32;
    let limit = radius * radius;
    for y in top.saturating_sub(radius)..height {
        let dy = top.saturating_sub(y);
        let first = if dy == 0 { w } else { 0 };
        for x in first..(w + radius).min(width) {
            let dx = (x + 1).saturating_sub(w);
            let d = dy * dy + dx * dx;
            if d >= limit {
                continue;
            }
            let falloff = ((limit - d) * 256 / limit) as u32;
            let gain = 256 - ((opacity * falloff * falloff) >> 16);
            let index = y * width + if right { width - 1 - x } else { x };
            for channel in &mut next[index][..3] {
                *channel = ((u32::from(*channel) * gain + 128) >> 8) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests;

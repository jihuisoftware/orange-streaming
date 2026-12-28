//! Two-tone wipes on opaque RGBA rows. Boundaries use 1/256-pixel units.
//! Only a boundary pixel needs a weighted sum. The interiors are contiguous
//! fills and copies, even on a portrait canvas. No extra frame allocation.
#[cfg(test)]
mod tests;
use super::{Effect, SCALE};
use crate::scene::transition::Palette;

const Q: usize = 256;
type Pixel = [u8; 4];

#[derive(Clone, Copy)]
enum Ink {
    Old,
    New,
    Solid([u8; 3]),
}

struct Row<'a> {
    old: &'a [Pixel],
    new: &'a mut [Pixel],
    x: usize,
    sum: [u32; 3],
}
impl Row<'_> {
    // Adjacent spans share fractional pixels. Accumulate all contributions
    // before replacing a pixel, including when both stripes are subpixel.
    fn partial(&mut self, end: usize, ink: Ink) {
        let index = self.x / Q;
        let rgb = match ink {
            Ink::Old => self.old[index],
            Ink::New => self.new[index],
            Ink::Solid([r, g, b]) => [r, g, b, 255],
        };
        for (total, c) in self.sum.iter_mut().zip(rgb) {
            *total += u32::from(c) * (end - self.x) as u32;
        }
        if end.is_multiple_of(Q) {
            for (dst, n) in self.new[index][..3].iter_mut().zip(self.sum) {
                *dst = ((n + 128) >> 8) as u8;
            }
            self.sum = [0; 3];
        }
        self.x = end;
    }

    fn to(&mut self, end: i64, ink: Ink) {
        let end = end.clamp(0, (self.new.len() * Q) as i64) as usize;
        if end <= self.x {
            return;
        }
        if !self.x.is_multiple_of(Q) {
            self.partial(end.min(self.x.next_multiple_of(Q)), ink);
            if end == self.x {
                return;
            }
        }
        let whole = self.x / Q..end / Q;
        match ink {
            Ink::Old => self.new[whole.clone()].copy_from_slice(&self.old[whole]),
            Ink::New => {}
            Ink::Solid([r, g, b]) => self.new[whole].fill([r, g, b, 255]),
        }
        self.x = end / Q * Q;
        if self.x != end {
            self.partial(end, ink);
        }
    }
}

pub(super) fn paint(
    effect: Effect,
    palette: Palette,
    amount: u64,
    width: usize,
    old: &[u8],
    new: &mut [u8],
) {
    let height = (new.len() / 4 / width) as i64;
    let w = width as i64;
    let unit = Q as i64;
    let right = w * unit;
    let center = right / 2;
    let diamond = matches!(effect, Effect::DiamondOpen(_));
    // The sweep leans one pixel for every four rows. The diamond has
    // 45-degree edges in both orientations. Advance the leading accent
    // one complete canvas span plus the band's width.
    let span = if diamond {
        (w + height) * unit / 2
    } else {
        (4 * w + height) * unit / 4
    };
    let front = (5 * span * amount as i64 + 2 * SCALE as i64) / (4 * SCALE as i64);
    let accent = Ink::Solid(palette.accent);
    let main = Ink::Solid(palette.main);
    let old = old.as_chunks::<4>().0.chunks_exact(width);
    let new = new.as_chunks_mut::<4>().0.chunks_exact_mut(width);
    for (y, (a, b)) in old.zip(new).enumerate() {
        let mut row = Row {
            old: a,
            new: b,
            x: 0,
            sum: [0; 3],
        };
        let y = 2 * y as i64 + 1;
        let offset = if diamond {
            (y - height).abs() * unit / 2
        } else {
            y * unit / 8
        };
        let outer = (front - offset).max(0);
        let body = (outer - span / 16).max(0);
        let inner = (outer - span / 4).max(0);
        if diamond {
            row.to(center - outer, Ink::Old);
            row.to(center - body, accent);
            row.to(center - inner, main);
            row.to(center + inner, Ink::New);
            row.to(center + body, main);
            row.to(center + outer, accent);
            row.to(right, Ink::Old);
        } else if matches!(effect, Effect::SweepRight(_)) {
            row.to(inner, Ink::New);
            row.to(body, main);
            row.to(outer, accent);
            row.to(right, Ink::Old);
        } else {
            row.to(right - outer, Ink::Old);
            row.to(right - body, accent);
            row.to(right - inner, main);
            row.to(right, Ink::New);
        }
    }
}

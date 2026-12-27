//! Text crawls run on the same per-visit 48 kHz clock as layer motion.
//! Only the style travels in a layout. The text stays in the ordinary slot.
#[cfg(test)]
mod tests;
use super::{Canvas, Rect, SCALE};
use crate::{signal::SAMPLE_RATE, video::Resolution};
use ab_glyph::{Font, ScaleFont};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ticker {
    pub direction: Direction,
    /// Pixels per second at the reference 720 pixel short edge.
    pub speed: u16,
    /// Blank space between copies, in the same reference pixels.
    pub gap: u16,
    pub repeat: bool,
    pub from_edge: bool,
    pub background: Option<[u8; 3]>,
}
impl Default for Ticker {
    fn default() -> Self {
        Self {
            direction: Direction::Left,
            speed: 100,
            gap: 120,
            repeat: true,
            from_edge: false,
            background: Some([23, 38, 57]),
        }
    }
}

struct Metrics {
    em: f32,
    padding: f32,
    width: u32,
    height: u32,
    lead: u32,
    period: u32,
    edge: u32,
}

fn line(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().map(|c| if c == '\n' { ' ' } else { c })
}

impl Ticker {
    pub const SPEED: std::ops::RangeInclusive<u16> = 20..=480;
    pub const GAP: std::ops::RangeInclusive<u16> = 0..=1440;
    pub(super) fn validate(self) -> Result<(), &'static str> {
        if !Self::SPEED.contains(&self.speed) || !Self::GAP.contains(&self.gap) {
            return Err("滚动文字速度或间距超出范围");
        }
        Ok(())
    }

    fn metrics(
        self,
        text: &str,
        size: u16,
        w: u32,
        h: u32,
        edge: u32,
    ) -> Result<Metrics, &'static str> {
        self.validate()?;
        let font = super::typography::font()?;
        // Long lines retain their font size. Only a shallow viewport can
        // reduce it, unlike a static title which must fit both dimensions.
        let em = (f32::from(size) * edge as f32 / 720.).min(h as f32 / 1.2);
        let scaled = font.as_scaled(em);
        let padding = (em * 0.12).ceil();
        let mut advance = padding * 2.;
        for c in line(text) {
            let id = font.glyph_id(c);
            if !c.is_whitespace() && id.0 == 0 {
                return Err("文字包含当前字体不支持的字符");
            }
            advance += scaled.h_advance(id);
        }
        let width = advance.ceil().max(1.) as u32;
        let height = (em * 1.2).ceil().max(1.) as u32;
        let height = height.min(h);
        if w == 0 || h == 0 || u64::from(width) * u64::from(height) > 12 * 1024 * 1024 {
            return Err("滚动文字过大，请减小字号或缩短文字");
        }
        Ok(Metrics {
            em,
            padding,
            width,
            height,
            lead: if self.from_edge { w } else { 0 },
            period: width + (u32::from(self.gap) * edge + 360) / 720,
            edge,
        })
    }

    pub fn first_pass_ms(
        self,
        text: &str,
        size: u16,
        canvas: Canvas,
        bounds: Rect,
        resolution: Resolution,
    ) -> Result<u32, &'static str> {
        let (w, h) = resolution.size(canvas);
        let m = self.metrics(
            text,
            size,
            w * u32::from(bounds.w) / u32::from(SCALE),
            h * u32::from(bounds.h) / u32::from(SCALE),
            resolution.short_edge(),
        )?;
        let distance = m.lead + if self.repeat { m.period } else { m.width };
        let ms =
            (u64::from(distance) * 720 * 1000).div_ceil(u64::from(m.edge) * u64::from(self.speed));
        Ok(ms as u32)
    }

    // Keep sub-pixel time in the programme clock. Snowballing rounded
    // frame deltas would make a loop drift between 25 and 30 fps.
    fn phase(self, m: &Metrics, sample: u64) -> u32 {
        let px = u128::from(sample) * u128::from(self.speed) * u128::from(m.edge)
            / (720 * u128::from(SAMPLE_RATE));
        let lead = u128::from(m.lead);
        if px < lead {
            return px as u32;
        }
        let travelled = px - lead;
        m.lead
            + if self.repeat {
                (travelled % u128::from(m.period)) as u32
            } else {
                travelled.min(u128::from(m.width)) as u32
            }
    }

    fn column(self, m: &Metrics, phase: u32, output: u32, x: u32) -> Option<u32> {
        let forward = match self.direction {
            Direction::Left => x,
            Direction::Right => output - 1 - x,
        };
        let distance = (phase + forward).checked_sub(m.lead)?;
        let offset = if self.repeat {
            distance % m.period
        } else {
            distance
        };
        if offset >= m.width {
            return None;
        }
        Some(match self.direction {
            Direction::Left => offset,
            Direction::Right => m.width - 1 - offset,
        })
    }
}

/// One alpha strip per canvas plus a single fixed-size RGBA viewport.
/// Rasterization and allocation happen before the first programme frame.
pub(super) struct Face {
    style: Ticker,
    metrics: Metrics,
    alpha: Vec<u8>,
    colors: Box<[[u8; 4]; 256]>,
    columns: Vec<usize>,
    last: Option<u32>,
}
impl Face {
    pub fn prepare(
        style: Ticker,
        text: &str,
        size: u16,
        rgb: [u8; 3],
        w: u32,
        h: u32,
        edge: u32,
    ) -> Result<(Box<Self>, Arc<RgbaImage>), &'static str> {
        let m = style.metrics(text, size, w, h, edge)?;
        let font = super::typography::font()?;
        let scaled = font.as_scaled(m.em);
        let mut alpha = vec![0u8; (m.width * m.height) as usize];
        let baseline = (m.height as f32 - m.em) / 2. + scaled.ascent();
        let mut x = m.padding;
        for ch in line(text) {
            let id = font.glyph_id(ch);
            let glyph = id.with_scale_and_position(m.em, ab_glyph::point(x, baseline));
            if let Some(outline) = font.outline_glyph(glyph) {
                let origin = outline.px_bounds().min;
                outline.draw(|dx, dy, a| {
                    let px = (origin.x as i32 + dx as i32) as u32;
                    let py = (origin.y as i32 + dy as i32) as u32;
                    if px < m.width && py < m.height {
                        let cell = &mut alpha[(py * m.width + px) as usize];
                        *cell = (*cell).max((a * 255.).round() as u8);
                    }
                });
            }
            x += scaled.h_advance(id);
        }
        let colors = Box::new(std::array::from_fn(|a| {
            if let Some(bg) = style.background {
                let mix = |i: usize| {
                    ((usize::from(rgb[i]) * a + usize::from(bg[i]) * (255 - a) + 127) / 255) as u8
                };
                [mix(0), mix(1), mix(2), 255]
            } else {
                [rgb[0], rgb[1], rgb[2], a as u8]
            }
        }));
        let mut surface = Arc::new(RgbaImage::from_pixel(w, h, image::Rgba(colors[0])));
        let mut face = Box::new(Self {
            style,
            metrics: m,
            alpha,
            colors,
            columns: vec![0; w as usize],
            last: None,
        });
        face.update(0, &mut surface);
        Ok((face, surface))
    }
    pub(super) fn finished_at(&self, elapsed: u64) -> bool {
        !self.style.repeat
            && self.style.phase(&self.metrics, elapsed) == self.metrics.lead + self.metrics.width
    }

    pub fn hidden(&self) -> bool {
        !self.style.repeat && self.last == Some(self.metrics.lead + self.metrics.width)
    }
    pub fn update(&mut self, sample: u64, surface: &mut Arc<RgbaImage>) -> bool {
        let m = &self.metrics;
        let phase = self.style.phase(m, sample);
        if self.last == Some(phase) {
            return false;
        }
        self.last = Some(phase);
        if self.hidden() {
            return true;
        }
        let bitmap = Arc::get_mut(surface).expect("private ticker viewport");
        let width = bitmap.width();
        for (x, col) in self.columns.iter_mut().enumerate() {
            *col = self
                .style
                .column(m, phase, width, x as u32)
                .map_or(usize::MAX, |n| n as usize);
        }
        let top = ((bitmap.height() - m.height) / 2 * width) as usize;
        let pixels = bitmap.as_mut().as_chunks_mut::<4>().0;
        for (src, dst) in self
            .alpha
            .chunks_exact(m.width as usize)
            .zip(pixels[top..].chunks_exact_mut(width as usize))
        {
            for (pixel, col) in dst.iter_mut().zip(&self.columns) {
                let a = src.get(*col).copied().unwrap_or_default();
                *pixel = self.colors[usize::from(a)];
            }
        }
        true
    }
}

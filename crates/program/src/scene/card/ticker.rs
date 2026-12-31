//! A one-pass live card. The label stays in place, including when the
//! operator shows a moderated question or a reply. No per-frame allocation.
use super::{Canvas, FADE_SAMPLES, Graphic, Origin, Position, Resolution, Spec, panel};
use crate::scene::{ticker::Direction, typography};
use ab_glyph::{Font, ScaleFont};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ticker {
    pub spec: Spec,
    pub direction: Direction,
    pub reply: bool,
}

impl Ticker {
    pub fn validate(&self, origin: Option<Origin>) -> Result<(), &'static str> {
        if self.spec.scroll.is_some() {
            return Err("请只选择一个滚动方向");
        }
        if self.spec.seconds == 0 {
            return Err("滚动字幕条需要设置显示时长");
        }
        if self.reply {
            self.spec.validate_reply(origin)
        } else {
            self.spec.validate(origin)
        }
    }
}

pub(super) struct Strip {
    direction: Direction,
    body: RgbaImage,
    left: usize,
    width: usize,
    duration: u64,
}

impl Strip {
    fn offset(&self, elapsed: u64, duration: Option<u64>) -> isize {
        // A linked narration can extend the approved display time.
        let span = duration
            .unwrap_or(self.duration)
            .saturating_sub(2 * FADE_SAMPLES)
            .max(1);
        let at = elapsed.saturating_sub(FADE_SAMPLES).min(span);
        let travel = (self.width as u64 + u64::from(self.body.width())) * at / span;
        match self.direction {
            Direction::Left => self.width as isize - travel as isize,
            Direction::Right => travel as isize - self.body.width() as isize,
        }
    }
    pub(super) fn paint(
        &self,
        rgba: &mut [u8],
        stride: usize,
        x: usize,
        y: usize,
        elapsed: u64,
        duration: Option<u64>,
    ) {
        let offset = self.offset(elapsed, duration);
        let from = (-offset).max(0) as usize;
        let to = offset.max(0) as usize;
        let width = self.body.width() as usize;
        let len = (width - from).min(self.width - to) * 4;
        if len == 0 {
            return;
        }
        let start = y * stride + (x + self.left + to) * 4;
        for (i, row) in self.body.as_raw().chunks_exact(width * 4).enumerate() {
            let dest = start + i * stride;
            rgba[dest..dest + len].copy_from_slice(&row[4 * from..4 * from + len]);
        }
    }
}

impl Graphic {
    pub fn build_ticker(
        spec: &Spec,
        direction: Direction,
        canvas: Canvas,
        resolution: Resolution,
    ) -> Result<Self, &'static str> {
        spec.validate(None)?;
        let duration = spec.duration().ok_or("滚动字幕条需要设置显示时长")?;
        let (width, height) = resolution.size(canvas);
        let px = |value: u32| (value * resolution.short_edge() + 360) / 720;
        let padding = px(15);
        let w = width * 84 / 100;
        let h = px(60);
        let x = width * 8 / 100;
        let y = match spec.position {
            Position::Upper => height * 23 / 100,
            Position::Lower => height * 74 / 100 - h,
        };
        let font = typography::font()?;
        let measure = |text: &str, em: u32| {
            let scaled = font.as_scaled(em as f32);
            text.chars()
                .map(|c| scaled.h_advance(font.glyph_id(c)))
                .sum::<f32>()
                .ceil() as u32
                + px(6)
        };
        let title = spec.title.trim();
        let title_size = px(26);
        let badge = if title.is_empty() {
            px(6)
        } else {
            (measure(title, title_size) + 2 * padding).min(w * 40 / 100)
        };
        let (mut image, edges) = panel(spec.accent, w, h, badge, px(12));
        if !title.is_empty() {
            let label = typography::label(
                title,
                [15, 22, 35],
                title_size as u16,
                badge - 2 * padding,
                h,
            )?;
            image::imageops::overlay(&mut image, &label, padding.into(), 0);
        }
        let text = spec.text.trim();
        let size = px(34);
        let line = measure(text, size);
        if line > 8192 {
            return Err("滚动正文过长，请精简");
        }
        let letters = typography::label(text, [249, 251, 255], size as u16, line, h)?;
        let mut body = RgbaImage::from_pixel(line, h, Rgba([19, 27, 43, 255]));
        image::imageops::overlay(&mut body, &letters, 0, 0);
        let strip = Strip {
            direction,
            body,
            left: (badge + padding) as usize,
            width: (w - badge - 2 * padding) as usize,
            duration,
        };
        Ok(Self {
            image,
            x,
            y,
            width,
            height,
            edges,
            strip: Some(strip),
        })
    }

    pub fn ticker_direction(&self) -> Option<Direction> {
        self.strip.as_ref().map(|s| s.direction)
    }

    /// Show the same cropped line as the programme for a given sample.
    /// Only the desktop uses this allocation, never the encoder thread.
    pub fn ticker_preview(&self, elapsed: u64) -> Option<(u32, RgbaImage)> {
        let strip = self.strip.as_ref()?;
        let mut image = self.image.clone();
        let stride = image.width() as usize * 4;
        strip.paint(image.as_mut(), stride, 0, 0, elapsed, None);
        let fade = super::gain(elapsed, Some(strip.duration));
        if fade != 256 {
            for p in image.pixels_mut() {
                p[3] = ((u16::from(p[3]) * fade + 128) >> 8) as u8;
            }
        }
        Some((self.top(fade) as u32, image))
    }
}

#[cfg(test)]
mod tests;

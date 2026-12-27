//! Rasterize the ten digits and separator once, before the scene goes on
//! air. Only an integer second change touches the private bitmap.
use crate::scene::{
    timer::{Finish, Reading, Timer},
    typography,
};
use ab_glyph::{Font, ScaleFont, point};
use image::{Rgba, RgbaImage};
use std::sync::Arc;

pub(super) struct Face {
    pub(super) anchor: crate::scene::timer::live::Anchor,
    timer: Timer,
    glyphs: Vec<Vec<u8>>,
    cell: usize,
    height: usize,
    last: Option<Reading>,
    message: Option<RgbaImage>,
}

impl Face {
    pub(super) fn prepare(
        timer: &Timer,
        width: u32,
        height: u32,
        size: u16,
    ) -> Result<(Self, Arc<RgbaImage>), &'static str> {
        let font = typography::font()?;
        let chars = "0123456789:";
        let cells = timer
            .digits(timer.countdown.unwrap_or(crate::end_timer::MAX_SECONDS))
            .len();
        let nominal = font.as_scaled(100.);
        let advance = chars
            .chars()
            .map(|ch| nominal.h_advance(font.glyph_id(ch)))
            .fold(0., f32::max)
            / 100.;
        let show_bar = timer.bar && timer.countdown.is_some();
        let scale = (size as f32)
            .min(height as f32 / if show_bar { 1.2 } else { 1. })
            .min(width as f32 / (advance * cells as f32));
        let scaled = font.as_scaled(scale);
        let cell = (scale * advance).floor().max(1.) as usize;
        let rows = scale.floor().max(1.) as usize;
        let mut glyphs = Vec::with_capacity(chars.len());
        for ch in chars.chars() {
            let mut mask = vec![0; cell * rows];
            let id = font.glyph_id(ch);
            let outline = font
                .outline_glyph(id.with_scale_and_position(
                    scale,
                    point((cell as f32 - scaled.h_advance(id)) * 0.5, scaled.ascent()),
                ))
                .ok_or("字体缺少计时器字符")?;
            let origin = outline.px_bounds().min;
            outline.draw(|x, y, alpha| {
                let x = (origin.x as i32 + x as i32) as usize;
                let y = (origin.y as i32 + y as i32) as usize;
                if x < cell && y < rows {
                    mask[y * cell + x] = (alpha * 255.).round() as u8;
                }
            });
            glyphs.push(mask);
        }
        let message = if let Finish::Message { text } = &timer.finish {
            Some(typography::label(text, timer.rgb, size, width, height)?)
        } else {
            None
        };
        let mut out = RgbaImage::new(width, height);
        let mut face = Self {
            anchor: Default::default(),
            timer: timer.clone(),
            glyphs,
            cell,
            height: rows,
            last: None,
            message,
        };
        face.paint(0, &mut out);
        Ok((face, Arc::new(out)))
    }

    pub(super) fn hidden(&self) -> bool {
        self.last == Some(Reading::Hidden)
    }
    pub(super) fn update(&mut self, elapsed: u64, bitmap: &mut Arc<RgbaImage>) -> bool {
        let elapsed = self.anchor.elapsed(elapsed);
        if self.last == Some(self.timer.reading(elapsed)) {
            return false;
        }
        self.paint(elapsed, Arc::make_mut(bitmap));
        true
    }

    fn paint(&mut self, elapsed: u64, out: &mut RgbaImage) {
        let reading = self.timer.reading(elapsed);
        self.last = Some(reading);
        out.fill(0);
        let seconds = match reading {
            Reading::Hidden => return,
            Reading::Message => {
                if let Some(image) = &self.message {
                    out.copy_from_slice(image);
                }
                return;
            }
            Reading::Time(s) => s,
        };
        let caption = self.timer.digits(seconds);
        let [r, g, b] = if self.timer.countdown.is_some()
            && self.timer.warning_seconds != 0
            && seconds <= self.timer.warning_seconds
        {
            self.timer.warning_rgb
        } else {
            self.timer.rgb
        };
        let w = out.width() as usize;
        let h = out.height() as usize;
        let run = caption.len() * self.cell;
        let x0 = w.saturating_sub(run) / 2;
        let bar = if self.timer.bar && self.timer.countdown.is_some() {
            self.height / 14
        } else {
            0
        };
        let top = h.saturating_sub(self.height + bar * 2) / 2;
        for (i, ch) in caption.bytes().enumerate() {
            let mask = &self.glyphs[usize::from(ch - b'0')];
            for (y, row) in mask.chunks_exact(self.cell).enumerate() {
                for (x, alpha) in row.iter().enumerate() {
                    let px = x0 + i * self.cell + x;
                    if px < w && top + y < h {
                        out.put_pixel(px as u32, (top + y) as u32, Rgba([r, g, b, *alpha]));
                    }
                }
            }
        }
        if let Some(duration) = self.timer.countdown
            && bar > 0
        {
            let remaining = run * seconds as usize / duration as usize;
            for y in top + self.height + bar..(top + self.height + 2 * bar).min(h) {
                for x in 0..run.min(w - x0) {
                    out.put_pixel(
                        (x0 + x) as u32,
                        y as u32,
                        Rgba([r, g, b, if x < remaining { 255 } else { 55 }]),
                    );
                }
            }
        }
    }
}

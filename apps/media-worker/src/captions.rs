use ab_glyph::{Font, FontArc, ScaleFont, point};
use orange_program::canvas::Canvas;
#[cfg(not(target_os = "macos"))]
use std::path::PathBuf;

#[cfg(target_os = "macos")]
pub fn system_font() -> std::io::Result<FontArc> {
    let bytes = orange_program::scene::chinese_font().map_err(std::io::Error::other)?;
    FontArc::try_from_vec(bytes).map_err(std::io::Error::other)
}

#[cfg(not(target_os = "macos"))]
pub fn system_font() -> std::io::Result<FontArc> {
    let root = std::env::var_os("SystemRoot")
        .ok_or_else(|| std::io::Error::other("找不到 Windows 字体目录"))?;
    let dir = PathBuf::from(root).join("Fonts");
    for name in ["msyh.ttc", "simhei.ttf", "simsun.ttc"] {
        if let Ok(bytes) = std::fs::read(dir.join(name))
            && let Ok(font) = FontArc::try_from_vec(bytes)
            && font.glyph_id('播').0 != 0
        {
            return Ok(font);
        }
    }
    Err(std::io::Error::other(
        "播报字幕需要中文字体，请安装微软雅黑、黑体或宋体，或关闭本场字幕",
    ))
}

pub struct Cue {
    text: String,
    title: String,
    position: usize,
    total: usize,
}
impl Cue {
    pub fn new(text: &str, title: &str, position: usize, total: usize) -> Self {
        Self {
            text: text.to_owned(),
            title: title.to_owned(),
            position,
            total: total.max(1),
        }
    }
}

#[derive(Default)]
struct Line {
    text: String,
    rows: Vec<String>,
    ends: Vec<usize>,
    selected: Option<usize>,
    mask: Vec<u8>,
    width: usize,
    height: usize,
}
impl Line {
    fn prepare(&mut self, text: &str, cue: &Cue, font: &FontArc, size: f32, limit: usize) {
        let scaled = font.as_scaled(size);
        if self.text != text {
            self.text = text.to_owned();
            self.rows.clear();
            self.ends.clear();
            self.selected = None;
            let mut row = String::new();
            let mut advance = 0.;
            let mut count = 0;
            for ch in text.chars() {
                let c = if ch.is_whitespace() { ' ' } else { ch };
                let step = scaled.h_advance(font.glyph_id(c));
                if !row.is_empty() && advance + step > limit as f32 {
                    self.rows.push(std::mem::take(&mut row));
                    self.ends.push(count);
                    advance = 0.;
                }
                row.push(c);
                advance += step;
                count += 1;
            }
            if !row.is_empty() {
                self.rows.push(row);
                self.ends.push(count);
            }
        }
        let Some(&last) = self.ends.last() else {
            return;
        };
        // Page timing follows the clip's encoded sample cursor. No phoneme alignment is assumed.
        let at = (cue.position.saturating_mul(last) / cue.total).min(last - 1);
        let idx = self.ends.partition_point(|&end| end <= at);
        if self.selected == Some(idx) {
            return;
        }
        self.selected = Some(idx);
        let row = &self.rows[idx];
        let pad = 9usize;
        self.width = (row
            .chars()
            .map(|ch| scaled.h_advance(font.glyph_id(ch)))
            .sum::<f32>()
            .ceil() as usize)
            .min(limit)
            + 2 * pad;
        self.height = size.ceil() as usize + 2 * pad;
        self.mask.resize(self.width * self.height, 0);
        self.mask.fill(0);
        let mut pen = pad as f32;
        for ch in row.chars() {
            let id = font.glyph_id(ch);
            let glyph = id.with_scale_and_position(size, point(pen, pad as f32 + scaled.ascent()));
            if let Some(outline) = font.outline_glyph(glyph) {
                let bounds = outline.px_bounds();
                outline.draw(|x, y, coverage| {
                    let x = bounds.min.x as i32 + x as i32;
                    let y = bounds.min.y as i32 + y as i32;
                    if (0..self.width as i32).contains(&x) && (0..self.height as i32).contains(&y) {
                        let cell = &mut self.mask[y as usize * self.width + x as usize];
                        *cell = (*cell).max((coverage * 255.).round() as u8);
                    }
                });
            }
            pen += scaled.h_advance(id);
        }
    }
    fn draw(&self, rgba: &mut [u8], stride: usize, x: usize, y: usize) {
        if self.selected.is_none() {
            return;
        }
        for (j, row) in self.mask.chunks_exact(self.width).enumerate() {
            let start = ((y + j) * stride + x) * 4;
            for (pixel, &coverage) in rgba[start..start + self.width * 4]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(row)
            {
                for channel in &mut pixel[..3] {
                    let background = u32::from(*channel) / 5 + 12;
                    *channel = ((background * (255 - u32::from(coverage))
                        + 250 * u32::from(coverage))
                        / 255) as u8;
                }
            }
        }
    }
}

pub struct Overlay {
    font: FontArc,
    size: (u32, u32),
    speech: Line,
    title: Line,
}
impl Overlay {
    pub fn new(
        font: FontArc,
        canvas: Canvas,
        resolution: orange_program::video::Resolution,
    ) -> Self {
        Self {
            font,
            size: resolution.size(canvas),
            speech: Line::default(),
            title: Line::default(),
        }
    }
    pub fn paint(&mut self, cue: &Cue, rgba: &mut [u8]) {
        let (w, h) = self.size;
        let scale = w.min(h) as f32 / 720.;
        let (w, h) = (w as usize, h as usize);
        let limit = w * 80 / 100 - 18;
        self.speech
            .prepare(&cue.text, cue, &self.font, 40. * scale, limit);
        self.speech.draw(
            rgba,
            w,
            (w - self.speech.width) / 2,
            h * 87 / 100 - self.speech.height,
        );
        if !cue.title.is_empty() {
            self.title
                .prepare(&cue.title, cue, &self.font, 36. * scale, limit);
            self.title.draw(rgba, w, w / 10, h / 10);
        }
    }
}

//! Presenter speech and product titles. Both the desk rehearsal and native
//! programme use the same layout, font, page clock and card exclusion area.
use crate::{canvas::Canvas, scene::card::Graphic, video::Resolution};
pub mod live;
use ab_glyph::{Font, FontArc, ScaleFont, point};
#[cfg(test)]
mod tests;
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignment {
    Left,
    #[default]
    Center,
    Right,
}
impl Alignment {
    fn offset(self, extra: usize) -> usize {
        match self {
            Self::Left => 0,
            Self::Center => extra / 2,
            Self::Right => extra,
        }
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Classic,
    Yellow,
    Paper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Style {
    pub size: u8,
    pub lines: u8,
    pub left: u8,
    pub right: u8,
    pub bottom: u8,
    pub alignment: Alignment,
    pub theme: Theme,
    pub show_title: bool,
    pub title_size: u8,
    pub title_top: u8,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            size: 40,
            lines: 1,
            left: 10,
            right: 10,
            bottom: 13,
            alignment: Alignment::Center,
            theme: Theme::Classic,
            show_title: true,
            title_size: 36,
            title_top: 10,
        }
    }
}
impl Style {
    pub const SIZE: std::ops::RangeInclusive<u8> = 24..=56;
    pub const SIDE: std::ops::RangeInclusive<u8> = 5..=30;
    pub const BOTTOM: std::ops::RangeInclusive<u8> = 13..=36;
    pub const TITLE_SIZE: std::ops::RangeInclusive<u8> = 22..=42;
    pub const TOP: std::ops::RangeInclusive<u8> = 5..=16;
    pub fn validate(self) -> Result<(), &'static str> {
        if !Self::SIZE.contains(&self.size)
            || !(1..=2).contains(&self.lines)
            || !Self::SIDE.contains(&self.left)
            || !Self::SIDE.contains(&self.right)
            || !Self::BOTTOM.contains(&self.bottom)
            || !Self::TITLE_SIZE.contains(&self.title_size)
            || !Self::TOP.contains(&self.title_top)
        {
            return Err("播报字幕字号、行数或边距超出范围");
        }
        Ok(())
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layout {
    pub landscape: Style,
    pub portrait: Style,
}
impl Layout {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        self.landscape.validate()?;
        self.portrait.validate()
    }
    pub fn style(&self, canvas: Canvas) -> Style {
        match canvas {
            Canvas::Landscape => self.landscape,
            Canvas::Portrait => self.portrait,
        }
    }
}

pub fn system_font() -> Result<FontArc, &'static str> {
    crate::scene::typography::font().cloned()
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

const PAD: usize = 9;

#[derive(Default)]
struct Panel {
    text: String,
    rows: Vec<String>,
    ends: Vec<usize>,
    selected: Option<usize>,
    mask: Vec<u8>,
    width: usize,
    height: usize,
}

struct Format {
    size: f32,
    limit: usize,
    lines: usize,
    alignment: Alignment,
}

impl Panel {
    fn prepare(&mut self, text: &str, cue: &Cue, font: &FontArc, format: Format) {
        let Format {
            size,
            limit,
            lines,
            alignment,
        } = format;
        let scaled = font.as_scaled(size);
        if self.text != text {
            self.text = text.to_owned();
            self.rows.clear();
            self.ends.clear();
            self.selected = None;
            self.width = 0;
            self.height = 0;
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
        // Derive pages from the encoded sample cursor, including seeks back
        // into an earlier page. This is proportional timing, not word alignment.
        let at = (cue.position.saturating_mul(last) / cue.total).min(last - 1);
        let first = self.ends.partition_point(|&end| end <= at) / lines * lines;
        if self.selected == Some(first) {
            return;
        }
        self.selected = Some(first);
        let rows = &self.rows[first..(first + lines).min(self.rows.len())];
        let width = |row: &String| {
            (row.chars()
                .map(|ch| scaled.h_advance(font.glyph_id(ch)))
                .sum::<f32>()
                .ceil() as usize)
                .min(limit)
        };
        let inner = rows.iter().map(width).max().unwrap_or(0);
        let pitch = (size * 1.15).ceil() as usize;
        self.width = inner + 2 * PAD;
        self.height = size.ceil() as usize + pitch * (rows.len() - 1) + 2 * PAD;
        self.mask.resize(self.width * self.height, 0);
        self.mask.fill(0);
        for (i, row) in rows.iter().enumerate() {
            let mut pen = (PAD + alignment.offset(inner - width(row))) as f32;
            let baseline = (PAD + i * pitch) as f32 + scaled.ascent();
            for ch in row.chars() {
                let id = font.glyph_id(ch);
                let glyph = id.with_scale_and_position(size, point(pen, baseline));
                if let Some(outline) = font.outline_glyph(glyph) {
                    let bounds = outline.px_bounds();
                    outline.draw(|x, y, coverage| {
                        let x = (bounds.min.x as i32 + x as i32) as usize;
                        let y = (bounds.min.y as i32 + y as i32) as usize;
                        if x < self.width && y < self.height {
                            let cell = &mut self.mask[y * self.width + x];
                            *cell = (*cell).max((coverage * 255.).round() as u8);
                        }
                    });
                }
                pen += scaled.h_advance(id);
            }
        }
    }

    fn draw(&self, rgba: &mut [u8], stride: usize, x: usize, y: usize, theme: Theme) {
        if self.selected.is_none() {
            return;
        }
        let (bg, fg) = match theme {
            Theme::Classic => ([0u32; 3], [250u32; 3]),
            Theme::Yellow => ([13, 20, 33], [255, 229, 76]),
            Theme::Paper => ([249, 248, 242], [22, 32, 46]),
        };
        for (j, row) in self.mask.chunks_exact(self.width).enumerate() {
            let start = ((y + j) * stride + x) * 4;
            for (pixel, &coverage) in rgba[start..start + self.width * 4]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(row)
            {
                let a = u32::from(coverage);
                for i in 0..3 {
                    let background = if theme == Theme::Classic {
                        u32::from(pixel[i]) / 5 + 12
                    } else {
                        bg[i]
                    };
                    pixel[i] = ((background * (255 - a) + fg[i] * a) / 255) as u8;
                }
            }
        }
    }
}

pub struct Overlay {
    font: FontArc,
    size: (u32, u32),
    style: Style,
    show_speech: bool,
    speech: Panel,
    title: Panel,
}
impl Overlay {
    pub fn new(canvas: Canvas, resolution: Resolution, style: Style) -> Result<Self, &'static str> {
        style.validate()?;
        Ok(Self {
            font: system_font()?,
            size: resolution.size(canvas),
            style,
            show_speech: true,
            speech: Panel::default(),
            title: Panel::default(),
        })
    }
    /// Invalidate both raster caches when the same phrase is restyled.
    pub fn configure(&mut self, view: live::View) -> Result<(), &'static str> {
        if self.style != view.style || self.show_speech != view.speech {
            view.style.validate()?;
            self.style = view.style;
            self.show_speech = view.speech;
            self.speech = Panel::default();
            self.title = Panel::default();
        }
        Ok(())
    }
    /// Page numbers for the local rehearsal. An empty cue has no page.
    pub fn page(&self) -> Option<(usize, usize)> {
        let lines = usize::from(self.style.lines);
        Some((
            self.speech.selected? / lines + 1,
            self.speech.rows.len().div_ceil(lines),
        ))
    }

    pub fn paint(&mut self, cue: &Cue, rgba: &mut [u8], card: Option<&Graphic>) {
        let (w, h) = self.size;
        let scale = w.min(h) as f32 / 720.;
        let (w, h) = (w as usize, h as usize);
        if rgba.len() != w * h * 4 {
            return;
        }
        let s = self.style;
        let left = w * usize::from(s.left) / 100;
        let width = w * (100 - usize::from(s.left) - usize::from(s.right)) / 100;
        let limit = width - 2 * PAD;
        if self.show_speech {
            self.speech.prepare(
                &cue.text,
                cue,
                &self.font,
                Format {
                    size: f32::from(s.size) * scale,
                    limit,
                    lines: usize::from(s.lines),
                    alignment: s.alignment,
                },
            );
        }
        let title = s.show_title && !cue.title.is_empty();
        if title {
            self.title.prepare(
                &cue.title,
                cue,
                &self.font,
                Format {
                    size: f32::from(s.title_size) * scale,
                    limit,
                    lines: 1,
                    alignment: Alignment::Left,
                },
            );
        }
        let gap = (h / 200).max(2);
        // A short final page stays on the same baseline as a full page,
        // even if just the shorter page would fit below an active card.
        let font_size = f32::from(s.size) * scale;
        let speech_height = font_size.ceil() as usize
            + 2 * PAD
            + if s.lines == 2 && self.speech.rows.len() > 1 {
                (font_size * 1.15).ceil() as usize
            } else {
                0
            };
        let mut y = h * (100 - usize::from(s.bottom)) / 100 - speech_height;
        let mut top = h * usize::from(s.title_top) / 100;
        // Hold the animation envelope for the full time a graphic is on air.
        // Upper cards leave room below. For lower cards try the selected
        // position first, then move the speech strip above the card.
        if let Some(graphic) = card {
            let occupied = graphic.occupied_rows();
            if occupied.start < h / 3 {
                top = top.min(occupied.start.saturating_sub(gap + self.title.height));
                y = y.max(occupied.end + gap).min(h - speech_height);
            } else if y < occupied.end + gap && y + speech_height + gap > occupied.start {
                y = occupied.start.saturating_sub(gap + speech_height);
            }
        }
        if self.show_speech {
            self.speech.draw(
                rgba,
                w,
                left + s.alignment.offset(width - self.speech.width),
                y + speech_height - self.speech.height,
                s.theme,
            );
        }
        if title {
            if self.show_speech && self.speech.selected.is_some() {
                top = top.min(y.saturating_sub(gap + self.title.height));
            }
            self.title.draw(rgba, w, left, top, s.theme);
        }
    }
}

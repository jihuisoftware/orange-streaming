//! A programme-wide graphic, independent of scene layers and presenter
//! captions. Rasterize once per approval, never on the frame thread.
pub mod deck;
pub mod poll;
pub mod ticker;
use crate::{canvas::Canvas, video::Resolution};
use ab_glyph::{Font, ScaleFont};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Accent {
    #[default]
    Orange,
    Jade,
    Blue,
    Rose,
}
impl Accent {
    pub const ALL: [Self; 4] = [Self::Orange, Self::Jade, Self::Blue, Self::Rose];
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Orange => [255, 165, 68],
            Self::Jade => [61, 222, 180],
            Self::Blue => [113, 181, 255],
            Self::Rose => [255, 135, 171],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Position {
    Upper,
    #[default]
    Lower,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub target: u8,
    pub connection: i64,
}
impl Origin {
    /// Reserved solely for rehearsed questions and replies. Never valid for
    /// a platform vote, publication target or real destination.
    pub fn practice(self) -> bool {
        self.target == 0 && self.connection > 0
    }
    pub fn valid(self) -> bool {
        (1..=16).contains(&self.target) && self.connection > 0
    }
    pub fn reply_title(self) -> &'static str {
        if self.practice() {
            "模拟回复"
        } else {
            "主播回复"
        }
    }
    pub fn destination(self) -> String {
        format!("target-{}", self.target)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub title: String,
    pub text: String,
    pub accent: Accent,
    pub position: Position,
    /// Saved operator cards only. Moderated live tickers carry a separate approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll: Option<super::ticker::Direction>,
    pub seconds: u16,
}
impl Default for Spec {
    fn default() -> Self {
        Self {
            title: String::new(),
            text: String::new(),
            accent: Accent::default(),
            position: Position::default(),
            scroll: None,
            seconds: 10,
        }
    }
}
pub const TITLE_LIMIT: usize = 16;
pub const TEXT_LIMIT: usize = 72;
pub const QUESTION: &str = "观众提问";
pub const PRACTICE_QUESTION: &str = "模拟提问";

impl Spec {
    pub fn validate(&self, origin: Option<Origin>) -> Result<(), &'static str> {
        if self.text.trim().is_empty()
            || self.text.chars().count() > TEXT_LIMIT
            || self.title.chars().count() > TITLE_LIMIT
        {
            return Err("请填写 1 至 72 字正文，标题最多 16 字");
        }
        if self.title.chars().chain(self.text.chars()).any(|c|c.is_control()||matches!(c,
            '\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')){
            return Err("请移除换行、方向控制或不可见字符");
        }
        if self.scroll.is_some() && (origin.is_some() || self.seconds == 0) {
            return Err("卡组滚动字幕条仅允许定时公告");
        }
        if self.seconds != 0 && !(3..=120).contains(&self.seconds) {
            return Err("显示时长应为 3 至 120 秒");
        }
        if let Some(o) = origin
            && (!(o.valid() && self.title == QUESTION
                || o.practice() && self.title == PRACTICE_QUESTION)
                || !(3..=30).contains(&self.seconds))
        {
            return Err("观众提问只允许显示 3 至 30 秒，请重新选择评论");
        }
        Ok(())
    }
    /// A visual reply stays tied to the moderated comment. A regular
    /// question cannot silently change its heading into a host endorsement.
    pub fn validate_reply(&self, origin: Option<Origin>) -> Result<(), &'static str> {
        self.validate(None)?;
        if self.scroll.is_some()
            || !(3..=30).contains(&self.seconds)
            || !origin.is_some_and(|o| (o.valid() || o.practice()) && self.title == o.reply_title())
        {
            return Err("请重新选择评论，以固定标题回复 3 至 30 秒");
        }
        Ok(())
    }

    pub fn motion_label(&self) -> &'static str {
        match self.scroll {
            Some(super::ticker::Direction::Left) => " · 向左滚动",
            Some(super::ticker::Direction::Right) => " · 向右滚动",
            None => "",
        }
    }

    pub fn duration(&self) -> Option<u64> {
        (self.seconds > 0).then_some(u64::from(self.seconds) * 48000)
    }
}

// Wrap each canvas separately. Preserve all characters, including long
// words without break opportunities. Prefer whitespace when it is nearby.
fn wrap(text: &str, size: u16, width: u32) -> Result<String, &'static str> {
    let font = super::typography::font()?;
    let scaled = font.as_scaled(f32::from(size));
    let mut tail = text.trim();
    let mut lines = Vec::new();
    while !tail.is_empty() {
        let mut advance = 0.;
        let mut cut = tail.len();
        let mut word = None;
        for (offset, ch) in tail.char_indices() {
            if ch.is_whitespace() && advance >= width as f32 * 0.6 {
                word = Some(offset);
            }
            advance += scaled.h_advance(font.glyph_id(ch));
            if advance > width as f32 {
                cut = word.unwrap_or(offset);
                break;
            }
        }
        if cut == 0 {
            return Err("信息卡文字无法排版");
        }
        lines.push(tail[..cut].trim_end());
        tail = tail[cut..].trim_start();
    }
    Ok(lines.join("\n"))
}

pub struct Graphic {
    pub image: RgbaImage,
    pub x: u32,
    pub y: u32,
    width: u32,
    height: u32,
    strip: Option<ticker::Strip>,
    // Visible horizontal span for each rounded row.
    edges: Vec<usize>,
}

fn panel(accent: Accent, w: u32, h: u32, stripe: u32, radius: u32) -> (RgbaImage, Vec<usize>) {
    let [r, g, b] = accent.rgb();
    let accent = Rgba([r, g, b, 255]);
    let mut image = RgbaImage::from_pixel(w, h, Rgba([19, 27, 43, 255]));
    let mut edges = Vec::with_capacity(h as usize);
    for row in 0..h {
        let d = radius.saturating_sub(row.min(h - row - 1) + 1);
        let edge = radius - (radius * radius - d * d).isqrt();
        edges.push(edge as usize);
        for col in 0..edge {
            image.put_pixel(col, row, Rgba([0; 4]));
            image.put_pixel(w - 1 - col, row, Rgba([0; 4]));
        }
        for col in edge..stripe {
            image.put_pixel(col, row, accent);
        }
    }
    (image, edges)
}

impl Graphic {
    pub fn build(
        spec: &Spec,
        canvas: Canvas,
        resolution: Resolution,
    ) -> Result<Self, &'static str> {
        spec.validate(None)?;
        if let Some(direction) = spec.scroll {
            return Self::build_ticker(spec, direction, canvas, resolution);
        }
        let (width, height) = resolution.size(canvas);
        let px = |n: u32| (n * resolution.short_edge() + 360) / 720;
        let pad = px(20);
        let stripe = px(6);
        let w = width * if canvas == Canvas::Portrait { 84 } else { 65 } / 100;
        let text_width = w - 2 * pad - stripe;
        let size = px(34) as u16;
        let text = wrap(&spec.text, size, text_width)?;
        let body_height = (text.lines().count() as u32 * px(41)).min(height * 23 / 100);
        let heading = if spec.title.trim().is_empty() {
            0
        } else {
            px(35)
        };
        let h = body_height + heading + 2 * px(15);
        let x = width * 8 / 100;
        let y = match spec.position {
            Position::Upper => height * 23 / 100,
            Position::Lower => height * 74 / 100 - h,
        };
        let (mut image, edges) = panel(spec.accent, w, h, stripe, px(13));
        let left = i64::from(pad + stripe);
        let top = px(15);
        if heading != 0 {
            let label = super::typography::label(
                spec.title.trim(),
                spec.accent.rgb(),
                px(25) as u16,
                text_width,
                px(30),
            )?;
            image::imageops::overlay(&mut image, &label, left, top.into());
        }
        let main = super::typography::label(&text, [249, 251, 255], size, text_width, body_height)?;
        image::imageops::overlay(&mut image, &main, left, (top + heading).into());
        Ok(Self {
            image,
            x,
            y,
            width,
            height,
            edges,
            strip: None,
        })
    }

    fn top(&self, fade: u16) -> usize {
        let rise = self.image.height() as usize * (256 - fade as usize) / 2048;
        let sign = if self.y < self.height / 3 { -1 } else { 1 };
        (self.y as isize + sign * rise as isize) as usize
    }

    /// Reserve the entire animation, including the travel during the fade.
    /// This prevents speech captions from moving on every entry/exit frame.
    pub(crate) fn occupied_rows(&self) -> std::ops::Range<usize> {
        let y = self.y as usize;
        let height = self.image.height() as usize;
        if self.y < self.height / 3 {
            y.saturating_sub(height / 8)..y + height
        } else {
            y..y + height + height / 8
        }
    }

    /// The protected frame and legal credit are drawn separately. The card
    /// uses safe areas between the title and speech captions on both layouts.
    pub fn paint(&self, rgba: &mut [u8], elapsed: u64, duration: Option<u64>) {
        let fade = gain(elapsed, duration);
        if fade == 0 || rgba.len() != self.width as usize * self.height as usize * 4 {
            return;
        }
        let stride = self.width as usize * 4;
        let top = self.top(fade);
        let row_len = self.image.width() as usize * 4;
        for (y, (src, edge)) in self
            .image
            .as_raw()
            .chunks_exact(row_len)
            .zip(&self.edges)
            .enumerate()
        {
            let start = (top + y) * stride + (self.x as usize + edge) * 4;
            let src = &src[edge * 4..row_len - edge * 4];
            let dst = &mut rgba[start..start + src.len()];
            if fade == 256 {
                dst.copy_from_slice(src);
            } else {
                for (d, &v) in dst.iter_mut().zip(src) {
                    *d = ((u16::from(*d) * (256 - fade) + u16::from(v) * fade + 128) >> 8) as u8;
                }
            }
        }
        // The entire pass lies between the entry and exit fades. Every
        // moving glyph is already composited against the opaque panel.
        if fade == 256
            && let Some(strip) = &self.strip
        {
            strip.paint(rgba, stride, self.x as usize, top, elapsed, duration);
        }
    }
}

/// Entry and exit fade length in programme samples.
pub const FADE_SAMPLES: u64 = 9600;
fn gain(elapsed: u64, duration: Option<u64>) -> u16 {
    let ramp = duration
        .map_or(elapsed, |d| d.saturating_sub(elapsed).min(elapsed))
        .min(FADE_SAMPLES);
    ((ramp * 256 + FADE_SAMPLES / 2) / FADE_SAMPLES) as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_before_font_or_device_access() {
        let mut spec = Spec {
            text: "Live".into(),
            ..Default::default()
        };
        for bad in [" ", "line\nline", "x\u{202e}y", "x\u{200b}"] {
            spec.text = bad.into();
            assert!(spec.validate(None).is_err());
        }
        spec.text = "字".repeat(73);
        assert!(spec.validate(None).is_err());
        spec.text.pop();
        spec.seconds = 0;
        assert!(spec.validate(None).is_ok() && spec.duration().is_none());
        let origin = Some(Origin {
            target: 1,
            connection: 2,
        });
        assert!(spec.validate(origin).is_err());
        spec.title = QUESTION.into();
        spec.seconds = 30;
        assert!(spec.validate(origin).is_ok());
        spec.seconds = 31;
        assert!(spec.validate(origin).is_err());
        let practice = Origin {
            target: 0,
            connection: 5,
        };
        assert!(!practice.valid());
        spec.seconds = 10;
        assert!(spec.validate(Some(practice)).is_err());
        spec.title = PRACTICE_QUESTION.into();
        assert!(spec.validate(origin).is_err());
        assert!(spec.validate(Some(practice)).is_ok());
    }
    #[test]
    fn reply_title_is_bound_to_the_source_and_always_expires() {
        let public = Origin {
            target: 2,
            connection: 8,
        };
        let local = Origin {
            target: 0,
            connection: 2,
        };
        let mut spec = Spec {
            title: "主播回复".into(),
            text: "橙色款有货。".into(),
            ..Default::default()
        };
        assert!(spec.validate_reply(Some(public)).is_ok());
        assert!(spec.validate(Some(public)).is_err());
        for origin in [
            None,
            Some(local),
            Some(Origin {
                target: 17,
                ..public
            }),
            Some(Origin {
                connection: 0,
                ..public
            }),
        ] {
            assert!(spec.validate_reply(origin).is_err());
        }
        for seconds in [0, 2, 31, 120] {
            spec.seconds = seconds;
            assert!(spec.validate_reply(Some(public)).is_err());
        }
        spec.seconds = 30;
        spec.title = "模拟回复".into();
        assert!(spec.validate_reply(Some(public)).is_err());
        assert!(spec.validate_reply(Some(local)).is_ok());
        spec.text = "".into();
        assert!(spec.validate_reply(Some(local)).is_err());
    }
    #[test]
    fn entry_and_exit_use_the_programme_clock() {
        for (sample, expected) in [
            (0, 0),
            (4800, 128),
            (9600, 256),
            (134400, 256),
            (139200, 128),
            (144000, 0),
            (160000, 0),
        ] {
            assert_eq!(gain(sample, Some(144000)), expected);
        }
        assert_eq!(gain(u64::MAX, None), 256);
    }
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn preview_and_output_share_corners_text_and_caption_clearance() {
        for res in Resolution::ALL {
            for canvas in [Canvas::Landscape, Canvas::Portrait] {
                for position in [Position::Lower, Position::Upper] {
                    let spec = Spec {
                        text: "观众提问 Live ".repeat(6),
                        title: QUESTION.into(),
                        position,
                        ..Default::default()
                    };
                    let g = Graphic::build(&spec, canvas, res).unwrap();
                    assert!(g.y > g.height / 5 && g.y + g.image.height() < g.height * 3 / 4);
                    let mut frame = [5, 7, 11, 255].repeat((g.width * g.height) as usize);
                    g.paint(&mut frame, 48000, spec.duration());
                    let mut white = 0;
                    for (x, y, p) in g.image.enumerate_pixels() {
                        let i = ((g.y + y) * g.width + g.x + x) as usize;
                        let actual = frame.as_chunks::<4>().0[i];
                        assert_eq!(actual, if p[3] == 0 { [5, 7, 11, 255] } else { p.0 });
                        white += usize::from(p[0] > 230 && p[1] > 230 && p[2] > 230);
                    }
                    assert!(white > 100);
                }
            }
        }
    }
}

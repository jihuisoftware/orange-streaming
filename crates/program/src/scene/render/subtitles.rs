//! A subtitle belongs to its displayed video rectangle. It is composited
//! after the video effects and before any higher layers or transition.
use super::{Draw, blend};
use crate::scene::subtitles::{Placement, Track};
use ab_glyph::{Font, FontArc, ScaleFont, point};
use std::sync::Arc;

pub(super) struct Overlay {
    track: Arc<Track>,
    placement: Placement,
    shift: i32,
    font: FontArc,
    size: f32,
    last: Option<(usize, [usize; 2])>,
    panel: Option<Panel>,
}
struct Panel {
    left: usize,
    top: usize,
    width: usize,
    mask: Vec<u8>,
}
impl Overlay {
    pub(super) fn prepare(
        track: Arc<Track>,
        placement: Placement,
        shift: i32,
        short_edge: usize,
    ) -> Result<Self, &'static str> {
        let font = crate::scene::typography::font()?.clone();
        if !*track.supported.get_or_init(|| {
            track.cues.iter().all(|cue| {
                cue.text
                    .chars()
                    .all(|c| c.is_whitespace() || font.glyph_id(c).0 != 0)
            })
        }) {
            return Err("字幕包含当前字体不支持的字符，请更换字幕或字体");
        }
        Ok(Self {
            track,
            placement,
            shift,
            font,
            size: short_edge as f32 * f32::from(placement.size) / 720.,
            last: None,
            panel: None,
        })
    }
    pub(super) fn update(&mut self, sample: Option<u64>, bounds: [usize; 2]) -> bool {
        let key = sample
            .and_then(|n| self.track.active(n, self.shift))
            .map(|i| (i, bounds));
        if key == self.last {
            return false;
        }
        self.last = key;
        self.panel = key.and_then(|(i, area)| self.raster(&self.track.cues[i].text, area));
        true
    }
    fn raster(&self, text: &str, [w, h]: [usize; 2]) -> Option<Panel> {
        if w < 8 || h < 6 {
            return None;
        }
        let lines: Vec<_> = text.lines().collect();
        let nominal = self.font.as_scaled(self.size);
        let widths: Vec<f32> = lines
            .iter()
            .map(|line| {
                line.chars()
                    .map(|ch| nominal.h_advance(self.font.glyph_id(ch)))
                    .sum()
            })
            .collect();
        let longest = widths.iter().copied().fold(1., f32::max);
        let line_height = self.size * 1.18;
        let padding = self.size * 0.24;
        let box_w = longest + padding * 2.;
        let box_h = line_height * lines.len() as f32 + padding * 2.;
        let scale = (w as f32 * 0.94 / box_w)
            .min(h as f32 * 0.90 / box_h)
            .min(1.);
        let width = (box_w * scale).ceil() as usize;
        let height = (box_h * scale).ceil() as usize;
        let left = (w - width) / 2;
        let centre = h * usize::from(self.placement.centre) / 100;
        let top = centre.saturating_sub(height / 2).min(h - height);
        let size = self.size * scale;
        let font = self.font.as_scaled(size);
        let mut mask = vec![0u8; width * height];
        for (i, line) in lines.iter().enumerate() {
            let mut x = (width as f32 - widths[i] * scale) / 2.;
            let y = (padding + line_height * i as f32) * scale + font.ascent() + size * 0.09;
            for ch in line.chars() {
                let id = self.font.glyph_id(ch);
                if let Some(g) = font.outline_glyph(id.with_scale_and_position(size, point(x, y))) {
                    let min = g.px_bounds().min;
                    g.draw(|dx, dy, alpha| {
                        let px = (min.x as i32 + dx as i32) as usize;
                        let py = (min.y as i32 + dy as i32) as usize;
                        if px < width && py < height {
                            let cell = &mut mask[py * width + px];
                            *cell = (*cell).max((255. * alpha).round() as u8);
                        }
                    });
                }
                x += font.h_advance(id);
            }
        }
        Some(Panel {
            left,
            top,
            width,
            mask,
        })
    }
    pub(super) fn paint(&self, layer: &Draw, row: &mut [[u8; 4]], first: usize, y: usize) {
        let Some(panel) = &self.panel else { return };
        let Some(line) = y.checked_sub(panel.top) else {
            return;
        };
        let start = line * panel.width;
        let Some(mask) = panel.mask.get(start..start + panel.width) else {
            return;
        };
        let lo = first.max(panel.left);
        let hi = (first + row.len()).min(panel.left + panel.width);
        let edge = layer.mask.get(y);
        for x in lo..hi {
            let v = u32::from(mask[x - panel.left]);
            let shade = (10 + 245 * v / 255) as u8;
            let mut alpha = 192 + 63 * v / 255;
            if let Some(edge) = edge {
                alpha = alpha * edge.interior(x.min(layer.columns.len() - 1 - x)) / 255;
            }
            blend(
                &mut row[x - first],
                [shade, shade, shade, alpha as u8],
                layer.opacity,
            );
        }
    }
}

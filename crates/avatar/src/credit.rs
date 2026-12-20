use crate::Result;
use ab_glyph::{Font, FontArc, ScaleFont, point};
use image::{Rgba, RgbaImage};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

type Label = ((u32, u32), Arc<RgbaImage>);
pub struct Credit {
    text: String,
    font: FontArc,
    labels: Mutex<Vec<Label>>,
}
impl Credit {
    pub fn new(text: String) -> Result<Self> {
        let dir = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join("Fonts");
        let fonts = [
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/STHeiti Light.ttc"),
            dir.join("segoeui.ttf"),
            dir.join("msyh.ttc"),
            dir.join("simsun.ttc"),
            PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
        ];
        for path in fonts {
            if let Ok(file) = std::fs::read(path)
                && let Ok(font) = FontArc::try_from_vec(file)
                && text
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .all(|c| font.glyph_id(c).0 != 0)
            {
                return Ok(Self {
                    text,
                    font,
                    labels: Default::default(),
                });
            }
        }
        Err("无法显示模型要求的署名，请安装支持作者姓名的系统字体".into())
    }
    fn label(&self, w: u32, h: u32) -> RgbaImage {
        let size = ((w.min(h) as f32) * 0.025).clamp(7., 32.);
        let font = self.font.as_scaled(size);
        let pad = (size * 0.32).ceil() as u32;
        let limit = (w as f32 * 0.86 - 2. * pad as f32).max(1.);
        let mut pen = 0.;
        let mut line = 0;
        let mut width = 0f32;
        let mut glyphs = vec![];
        let height = size.ceil() as u32;
        for ch in self.text.chars() {
            let id = self.font.glyph_id(ch);
            let advance = font.h_advance(id);
            if pen > 0. && pen + advance > limit {
                line += 1;
                pen = 0.;
            }
            glyphs.push(id.with_scale_and_position(
                size,
                point(
                    pad as f32 + pen,
                    (pad + line * height) as f32 + font.ascent(),
                ),
            ));
            pen += advance;
            width = width.max(pen);
        }
        let mut mask = RgbaImage::from_pixel(
            (width.ceil() as u32 + pad * 2).min(w),
            ((line + 1) * height + pad * 2).min(h),
            Rgba([20, 25, 24, 172]),
        );
        for g in glyphs {
            if let Some(g) = self.font.outline_glyph(g) {
                let bounds = g.px_bounds();
                g.draw(|x, y, k| {
                    let x = x as i32 + bounds.min.x as i32;
                    let y = y as i32 + bounds.min.y as i32;
                    if x >= 0
                        && y >= 0
                        && let Some(px) = mask.get_pixel_mut_checked(x as u32, y as u32)
                    {
                        let c = (20. + 230. * k) as u8;
                        *px = Rgba([c, c, c, (172. + 83. * k) as u8]);
                    }
                });
            }
        }
        mask
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn paint_rgba(&self, w: u32, h: u32, pixels: &mut [u8]) -> Result<()> {
        let mut view =
            image::ImageBuffer::<Rgba<u8>, _>::from_raw(w, h, pixels).ok_or("署名画布无效")?;
        self.paint(&mut view)
    }
    pub fn paint(&self, frame: &mut impl image::GenericImage<Pixel = Rgba<u8>>) -> Result<()> {
        let size = frame.dimensions();
        let mut cache = self.labels.lock().map_err(|_| "署名缓存不可用")?;
        let label = if let Some((_, l)) = cache.iter().find(|(s, _)| *s == size) {
            l.clone()
        } else {
            let l = Arc::new(self.label(size.0, size.1));
            if cache.len() >= 2 {
                cache.remove(0);
            }
            cache.push((size, l.clone()));
            l
        };
        let x = size.0 / 16;
        let y = size.1.saturating_sub(size.1 / 16 + label.height());
        for (i, j, pixel) in label.enumerate_pixels() {
            if x + i < size.0 && y + j < size.1 {
                let old = frame.get_pixel(x + i, y + j);
                frame.put_pixel(x + i, y + j, Rgba(crate::scene::over(pixel.0, old.0)));
            }
        }
        Ok(())
    }
}

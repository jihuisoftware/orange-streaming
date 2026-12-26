use ab_glyph::{Font, FontArc, ScaleFont, point};
use image::{Rgba, RgbaImage};
use std::{path::PathBuf, sync::OnceLock};

pub(super) fn font() -> Result<&'static FontArc, &'static str> {
    static CACHE: OnceLock<FontArc> = OnceLock::new();
    if let Some(font) = CACHE.get() {
        return Ok(font);
    }
    let f = FontArc::try_from_vec(chinese_font()?).map_err(|_| "无法打开中文字体")?;
    Ok(CACHE.get_or_init(|| f))
}

pub fn chinese_font() -> Result<Vec<u8>, &'static str> {
    let mut paths = Vec::<PathBuf>::new();
    if let Some(root) = std::env::var_os("SystemRoot") {
        let dir = PathBuf::from(root).join("Fonts");
        paths.extend(["msyh.ttc", "simhei.ttf", "simsun.ttc"].map(|name| dir.join(name)));
    }
    #[cfg(target_os = "macos")]
    paths.extend(
        [
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
        ]
        .map(PathBuf::from),
    );
    for path in paths {
        if let Ok(bytes) = std::fs::read(path)
            && let Ok(f) = ab_glyph::FontRef::try_from_slice(&bytes)
            && f.glyph_id('播').0 != 0
        {
            return Ok(bytes);
        }
    }
    Err("未找到可用的中文字体，无法生成文字图层")
}

// Rasterise at programme resolution for both preview and playout. Preserve
// glyph aspect ratio, fitting the longest line to the box if needed.
pub(super) fn label(
    text: &str,
    rgb: [u8; 3],
    size: u16,
    width: u32,
    height: u32,
) -> Result<RgbaImage, &'static str> {
    let font = font()?;
    if text
        .chars()
        .any(|ch| !ch.is_whitespace() && font.glyph_id(ch).0 == 0)
    {
        return Err("文字包含当前字体不支持的字符");
    }
    let base = font.as_scaled(f32::from(size));
    let lines: Vec<_> = text.split('\n').collect();
    let longest = lines
        .iter()
        .map(|line| {
            line.chars()
                .map(|ch| base.h_advance(font.glyph_id(ch)))
                .sum::<f32>()
        })
        .fold(1., f32::max);
    let line_height = f32::from(size) * 1.15;
    let scale = (width as f32 / longest)
        .min(height as f32 / (line_height * lines.len() as f32))
        .min(1.);
    let em = f32::from(size) * scale;
    let scaled = font.as_scaled(em);
    let top = (height as f32 - line_height * scale * lines.len() as f32) / 2.;
    let mut pixels = RgbaImage::new(width, height);
    for (row, line) in lines.iter().enumerate() {
        let baseline = top + line_height * scale * row as f32 + scaled.ascent() + em * 0.075;
        let mut x = 0.;
        for ch in line.chars() {
            let id = font.glyph_id(ch);
            let glyph = id.with_scale_and_position(em, point(x, baseline));
            if let Some(outline) = font.outline_glyph(glyph) {
                let origin = outline.px_bounds().min;
                outline.draw(|dx, dy, coverage| {
                    let px = origin.x as i32 + dx as i32;
                    let py = origin.y as i32 + dy as i32;
                    if let Some(p) = pixels.get_pixel_mut_checked(px as u32, py as u32) {
                        *p = Rgba([
                            rgb[0],
                            rgb[1],
                            rgb[2],
                            p[3].max((coverage * 255.).round() as u8),
                        ]);
                    }
                });
            }
            x += scaled.h_advance(id);
        }
    }
    Ok(pixels)
}

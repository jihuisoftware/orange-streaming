//! Orange's local encoder consumes limited-range BT.601 NV12. Some untagged
//! HD recordings are otherwise converted to RGB using a different matrix.
//! This override is explicit and never changes ordinary playback or capture.
use super::*;

const BAD: &str = "无法按本机节目色彩读取此帧，请改用系统默认色彩";
impl Reader {
    pub(in crate::player) fn studio_still(
        path: &Path,
        seek: u64,
        pts: i64,
        size: (u32, u32),
        current: impl Fn() -> bool,
    ) -> Result<Arc<RgbaImage>> {
        for back in [0, 48_000, 96_000] {
            let at = seek.saturating_sub(back);
            let mut reader = Self::open_format(path, VIDEO, at, true)?.ok_or(BAD)?;
            let mut last = None;
            for _ in 0..640 {
                if !current() {
                    return Err("已取消读取原帧");
                }
                let Some((when, sample)) = reader.next()? else {
                    break;
                };
                if last.is_some_and(|p| p >= when) || when > pts {
                    return Err(BAD);
                }
                last = Some(when);
                if when != pts {
                    continue;
                }
                let ty = reader.format()?;
                if unsafe { ty.GetGUID(&MF_MT_SUBTYPE) }.ok() != Some(MFVideoFormat_NV12) {
                    return Err(BAD);
                }
                let storage = video_size(&ty)?;
                let rect = aperture(&ty, storage, reader.original);
                if (rect.2 as u32, rect.3 as u32) != size {
                    return Err(BAD);
                }
                // Lock on a contiguous NV12 sample returns its linear layout.
                let pitch = unsafe { ty.GetUINT32(&MF_MT_DEFAULT_STRIDE) }
                    .ok()
                    .map(|n| n as usize)
                    .unwrap_or(storage.0);
                return bytes(&sample, |data| convert(data, storage, pitch, rect)).map(Arc::new);
            }
            if last.is_some() || at == 0 {
                break;
            }
        }
        Err(BAD)
    }
}

fn convert(
    data: &[u8],
    (sw, sh): (usize, usize),
    pitch: usize,
    (x0, y0, w, h): (usize, usize, usize, usize),
) -> Result<RgbaImage> {
    if sw == 0
        || sh == 0
        || sw > 4096
        || sh > 4096
        || !sw.is_multiple_of(2)
        || !sh.is_multiple_of(2)
        || !(sw..=65536).contains(&pitch)
        || data.len() != pitch * (sh + sh / 2)
        || w == 0
        || h == 0
        || w > sw
        || h > sh
        || x0 > sw - w
        || y0 > sh - h
    {
        return Err(BAD);
    }
    let (luma, uv) = data.split_at(sh * pitch);
    let rgb = |v: i32| ((v + 128) >> 8).clamp(0, 255) as u8;
    Ok(RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        let x = x0 + x as usize;
        let y = y0 + y as usize;
        let pair = y / 2 * pitch + (x & !1);
        let c = 298 * (i32::from(luma[y * pitch + x]) - 16);
        let d = i32::from(uv[pair]) - 128;
        let e = i32::from(uv[pair + 1]) - 128;
        image::Rgba([
            rgb(c + 409 * e),
            rgb(c - 100 * d - 208 * e),
            rgb(c + 516 * d),
            255,
        ])
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recording_still_bt601_keeps_chroma_pairs_and_ignores_padding() {
        let buf = [
            16, 235, 81, 81, 9, 9, 235, 16, 81, 81, 9, 9, 128, 128, 90, 240, 9, 9,
        ];
        let img = convert(&buf, (4, 2), 6, (1, 0, 3, 2)).unwrap();
        assert_eq!(img.get_pixel(0, 0).0, [255; 4]);
        assert_eq!(img.get_pixel(0, 1).0, [0, 0, 0, 255]);
        assert_eq!(img.get_pixel(1, 1).0, [255, 0, 0, 255]);
        assert!(convert(&buf[..17], (4, 2), 6, (0, 0, 4, 2)).is_err());
        assert!(convert(&buf, (4, 2), 6, (1, 0, 4, 2)).is_err());
        assert!(convert(&buf, (4, 2), usize::MAX, (0, 0, 4, 2)).is_err());
    }
}

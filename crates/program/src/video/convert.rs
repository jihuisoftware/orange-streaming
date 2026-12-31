//! Frame preparation shared by the native encoder adapters.
//! No scaling, allocation or access to row padding occurs here.

#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(all(target_os = "macos", target_arch = "aarch64", target_feature = "neon"))]
mod neon;
#[cfg(test)]
mod tests;

/// Convert packed RGBA into limited-range BT.601 NV12. Each pair of rows
/// produces two luma rows and one row of interleaved U and V samples.
/// Ignore alpha and round chroma once, after summing a complete 2x2 cell.
pub fn nv12(rgba: &[u8], w: usize, h: usize, out: &mut [u8]) -> Result<(), &'static str> {
    const BAD: &str = "invalid NV12 frame size";
    let n = w.checked_mul(h).ok_or(BAD)?;
    if w == 0
        || h == 0
        || !w.is_multiple_of(2)
        || !h.is_multiple_of(2)
        || n.checked_mul(4) != Some(rgba.len())
        || out.len() != n + n / 2
    {
        return Err(BAD);
    }
    let (y, uv) = out.split_at_mut(n);
    for ((src, dst), chroma) in rgba
        .chunks_exact(8 * w)
        .zip(y.chunks_exact_mut(2 * w))
        .zip(uv.chunks_exact_mut(w))
    {
        let (above, below) = dst.split_at_mut(w);
        nv12_pair(src, above, below, chroma)?;
    }
    Ok(())
}

/// Write the visible part of two luma rows and one interleaved chroma
/// row. The caller can supply independently pitched, noncontiguous planes.
/// No destination is touched on a shape error.
#[inline]
pub fn nv12_pair(
    rgba: &[u8],
    above: &mut [u8],
    below: &mut [u8],
    chroma: &mut [u8],
) -> Result<(), &'static str> {
    let w = above.len();
    if w == 0
        || !w.is_multiple_of(2)
        || below.len() != w
        || chroma.len() != w
        || w.checked_mul(8) != Some(rgba.len())
    {
        return Err("invalid NV12 row pair");
    }
    let (top, bottom) = rgba.split_at(4 * w);
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: CPU feature, input and all three output widths checked above.
        unsafe {
            avx2::rows(top, bottom, above, below, chroma);
        }
        return Ok(());
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64", target_feature = "neon"))]
    neon::rows(top, bottom, above, below, chroma);
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64", target_feature = "neon")))]
    rows(top, bottom, above, below, chroma);
    Ok(())
}

#[inline]
fn luma(p: u32) -> u8 {
    let [r, g, b, _] = p.to_le_bytes();
    ((66 * u32::from(r) + 129 * u32::from(g) + 25 * u32::from(b) + (16 << 8) + 128) >> 8) as u8
}

fn rows(top: &[u8], bottom: &[u8], above: &mut [u8], below: &mut [u8], uv: &mut [u8]) {
    let pairs = top
        .as_chunks::<8>()
        .0
        .iter()
        .zip(bottom.as_chunks::<8>().0)
        .zip(above.as_chunks_mut::<2>().0)
        .zip(below.as_chunks_mut::<2>().0)
        .zip(uv.as_chunks_mut::<2>().0);
    for ((((a, b), y0), y1), color) in pairs {
        let pair = |bytes: &[u8; 8]| {
            let (first, second) = bytes.split_at(4);
            (
                u32::from_le_bytes(first.try_into().unwrap()),
                u32::from_le_bytes(second.try_into().unwrap()),
            )
        };
        let (p, q) = pair(a);
        let (r, s) = pair(b);
        *y0 = [luma(p), luma(q)];
        *y1 = [luma(r), luma(s)];
        // Red and blue have independent 16-bit lanes. Four 8-bit components
        // sum to at most 1020, so the red lane never carries into blue.
        const RB: u32 = 0x00ff00ff;
        let packed = (p & RB) + (q & RB) + (r & RB) + (s & RB);
        let red = (packed & 0xffff) as i32;
        let blue = (packed >> 16) as i32;
        let green =
            (((p >> 8) & 255) + ((q >> 8) & 255) + ((r >> 8) & 255) + ((s >> 8) & 255)) as i32;
        *color = [
            ((-38 * red - 74 * green + 112 * blue + (128 << 10) + 512) >> 10) as u8,
            ((112 * red - 94 * green - 18 * blue + (128 << 10) + 512) >> 10) as u8,
        ];
    }
}

/// Reorder one visible row for an opaque Core Video pixel buffer.
/// Both slices must contain the same number of whole four-byte pixels.
pub fn bgra_row(input: &[u8], output: &mut [u8]) {
    assert_eq!(input.len(), output.len());
    assert!(input.len().is_multiple_of(4));
    for (dst, src) in output
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(input.as_chunks::<4>().0)
    {
        *dst = [src[2], src[1], src[0], 255];
    }
}

//! Apple silicon, eight pixels from each of two RGBA rows. Pitches and
//! plane alignment are independent. Each chroma sample covers a 2x2 cell.
use core::arch::aarch64::*;

#[inline]
#[target_feature(enable = "neon")]
fn y(p: uint8x8x4_t) -> uint8x8_t {
    // Maximum numerator is 60,324, so all eight lanes fit in u16.
    let r = vmull_u8(p.0, vdup_n_u8(66));
    let rg = vmlal_u8(r, p.1, vdup_n_u8(129));
    let rgb = vmlal_u8(rg, p.2, vdup_n_u8(25));
    vshrn_n_u16::<8>(vaddq_u16(rgb, vdupq_n_u16((16 << 8) + 128)))
}

#[inline]
#[target_feature(enable = "neon")]
fn cells(a: uint8x8_t, b: uint8x8_t) -> int16x4_t {
    // Widen adjacent columns before adding rows. No intermediate rounding.
    vreinterpret_s16_u16(vadd_u16(vpaddl_u8(a), vpaddl_u8(b)))
}

#[inline]
#[target_feature(enable = "neon")]
fn block(
    top: &[u8; 32],
    bottom: &[u8; 32],
    above: &mut [u8; 8],
    below: &mut [u8; 8],
    uv: &mut [u8; 8],
) {
    // SAFETY: this module requires NEON. Each unaligned load reads exactly
    // one 32-byte array. All three stores have separate 8-byte destinations.
    let (a, b) = unsafe { (vld4_u8(top.as_ptr()), vld4_u8(bottom.as_ptr())) };
    let r = cells(a.0, b.0);
    let g = cells(a.1, b.1);
    let b_sum = cells(a.2, b.2);
    let bias = vdupq_n_s32((128 << 10) + 512);
    let u = vmlal_n_s16(vmlal_n_s16(vmlal_n_s16(bias, r, -38), g, -74), b_sum, 112);
    let v = vmlal_n_s16(vmlal_n_s16(vmlal_n_s16(bias, r, 112), g, -94), b_sum, -18);
    // 16..=240 after shifting. Pack U0..U3, V0..V3 and zip the halves.
    let lanes = vcombine_s16(vshrn_n_s32::<10>(u), vshrn_n_s32::<10>(v));
    let bytes = vmovn_u16(vreinterpretq_u16_s16(lanes));
    let pairs = vzip1_u8(bytes, vext_u8::<4>(bytes, bytes));
    // SAFETY: fixed-length mutable arrays as above, no row padding.
    unsafe {
        vst1_u8(above.as_mut_ptr(), y(a));
        vst1_u8(below.as_mut_ptr(), y(b));
        vst1_u8(uv.as_mut_ptr(), pairs);
    }
}

#[inline]
pub(super) fn rows(top: &[u8], bottom: &[u8], above: &mut [u8], below: &mut [u8], uv: &mut [u8]) {
    let (a, a_tail) = top.as_chunks::<32>();
    let (b, b_tail) = bottom.as_chunks::<32>();
    let (y0, y0_tail) = above.as_chunks_mut::<8>();
    let (y1, y1_tail) = below.as_chunks_mut::<8>();
    let (c, c_tail) = uv.as_chunks_mut::<8>();
    for ((((p, q), up), down), chroma) in a.iter().zip(b).zip(y0).zip(y1).zip(c) {
        // SAFETY: this module is compiled only on NEON-enabled AArch64.
        unsafe {
            block(p, q, up, down, chroma);
        }
    }
    if !a_tail.is_empty() {
        super::rows(a_tail, b_tail, y0_tail, y1_tail, c_tail);
    }
}

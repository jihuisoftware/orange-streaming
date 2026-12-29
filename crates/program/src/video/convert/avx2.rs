// SAFETY: the caller checks AVX2 and exact plane dimensions before entry.
#[target_feature(enable = "avx2")]
pub(super) unsafe fn rows(
    top: &[u8],
    bottom: &[u8],
    above: &mut [u8],
    below: &mut [u8],
    uv: &mut [u8],
) {
    use std::arch::x86_64::*;
    // Eight RGBA pixels per load. Multiply (R,B) and (G,A) as pairs of
    // 16-bit lanes. Alpha's coefficient is always zero.
    let rb = _mm256_set1_epi32(0x00ff00ff);
    let y_rb = _mm256_set1_epi32((25 << 16) | 66);
    let y_ga = _mm256_set1_epi32(129);
    let y_bias = _mm256_set1_epi32((16 << 8) + 128);
    let uv_rb = _mm256_setr_epi16(
        -38, 112, 112, -18, -38, 112, 112, -18, -38, 112, 112, -18, -38, 112, 112, -18,
    );
    let uv_ga = _mm256_setr_epi16(
        -74, 0, -94, 0, -74, 0, -94, 0, -74, 0, -94, 0, -74, 0, -94, 0,
    );
    let uv_bias = _mm256_set1_epi32((128 << 10) + 512);
    let luma = |red_blue, green_alpha| {
        _mm256_srli_epi32::<8>(_mm256_add_epi32(
            y_bias,
            _mm256_add_epi32(
                _mm256_madd_epi16(red_blue, y_rb),
                _mm256_madd_epi16(green_alpha, y_ga),
            ),
        ))
    };
    debug_assert_eq!(top.len(), above.len() * 4);
    debug_assert_eq!(bottom.len(), top.len());
    debug_assert_eq!(below.len(), above.len());
    debug_assert_eq!(uv.len(), above.len());
    let mut i = 0;
    while i + 8 <= above.len() {
        // SAFETY: each source row holds four bytes per pixel. This block
        // reads 32 bytes per source and writes eight per destination.
        // All loads and stores support unaligned addresses.
        unsafe {
            let a = _mm256_loadu_si256(top.as_ptr().add(4 * i).cast());
            let b = _mm256_loadu_si256(bottom.as_ptr().add(4 * i).cast());
            let top_rb = _mm256_and_si256(a, rb);
            let bottom_rb = _mm256_and_si256(b, rb);
            let top_ga = _mm256_srli_epi16::<8>(a);
            let bottom_ga = _mm256_srli_epi16::<8>(b);
            let y = _mm256_packus_epi32(luma(top_rb, top_ga), luma(bottom_rb, bottom_ga));
            // Pair the rows, then adjacent columns. Components fit in ten
            // bits and cannot carry across the 16-bit lane boundary.
            let sum = _mm256_hadd_epi32(
                _mm256_add_epi16(top_rb, bottom_rb),
                _mm256_add_epi16(top_ga, bottom_ga),
            );
            let chroma = _mm256_srli_epi32::<10>(_mm256_add_epi32(
                uv_bias,
                _mm256_add_epi32(
                    _mm256_madd_epi16(_mm256_shuffle_epi32::<0x50>(sum), uv_rb),
                    _mm256_madd_epi16(_mm256_shuffle_epi32::<0xfa>(sum), uv_ga),
                ),
            ));
            // Each 128-bit half now carries four top, four bottom and four UV bytes.
            let bytes = _mm256_packus_epi16(y, _mm256_packus_epi32(chroma, chroma));
            let l = _mm256_castsi256_si128(bytes);
            let h = _mm256_extracti128_si256::<1>(bytes);
            let yy = _mm_unpacklo_epi32(l, h);
            _mm_storel_epi64(above.as_mut_ptr().add(i).cast(), yy);
            _mm_storel_epi64(below.as_mut_ptr().add(i).cast(), _mm_srli_si128::<8>(yy));
            _mm_storel_epi64(uv.as_mut_ptr().add(i).cast(), _mm_unpackhi_epi32(l, h));
        }
        i += 8;
    }
    if i < above.len() {
        super::rows(
            &top[i * 4..],
            &bottom[i * 4..],
            &mut above[i..],
            &mut below[i..],
            &mut uv[i..],
        );
    }
}

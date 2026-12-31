use super::*;

// Retain the original Windows scalar path as an independent byte oracle.
fn reference(rgba: &[u8], w: usize, h: usize, out: &mut [u8]) {
    let (y, uv) = out.split_at_mut(w * h);
    for row in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let mut sum = [0i32; 3];
            for k in [
                row * w + x,
                row * w + x + 1,
                (row + 1) * w + x,
                (row + 1) * w + x + 1,
            ] {
                let r = i32::from(rgba[k * 4]);
                let g = i32::from(rgba[k * 4 + 1]);
                let b = i32::from(rgba[k * 4 + 2]);
                y[k] = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
                sum[0] += r;
                sum[1] += g;
                sum[2] += b;
            }
            let [r, g, b] = sum;
            let i = row / 2 * w + x;
            uv[i] = (((-38 * r - 74 * g + 112 * b + 512) >> 10) + 128) as u8;
            uv[i + 1] = (((112 * r - 94 * g - 18 * b + 512) >> 10) + 128) as u8;
        }
    }
}

fn fixture(width: usize, height: usize) -> Vec<u8> {
    let mut seed = 17u32;
    (0..width * height * 4)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        })
        .collect()
}

#[test]
fn every_lane_and_tail_matches_the_original_with_unaligned_buffers() {
    for width in (2..=66).step_by(2).chain([540, 720, 960, 1080, 1280, 1920]) {
        let height = 14;
        let bytes = width * height * 3 / 2;
        let mut src = vec![37; 5];
        src.extend(fixture(width, height));
        let pixels = &src[5..];
        let mut expected = vec![0; bytes];
        reference(pixels, width, height, &mut expected);
        let mut target = vec![211; bytes + 4];
        nv12(pixels, width, height, &mut target[3..3 + bytes]).unwrap();
        assert_eq!(&target[..3], &[211; 3]);
        assert_eq!(target[bytes + 3], 211);
        assert_eq!(&target[3..3 + bytes], expected, "width {width}");
        for y in (0..height).step_by(2) {
            let mut first = vec![0; width];
            let mut second = vec![0; width];
            let mut uv = vec![0; width];
            let base = y * width;
            let chroma = width * height + base / 2;
            rows(
                &pixels[base * 4..(base + width) * 4],
                &pixels[(base + width) * 4..(base + 2 * width) * 4],
                &mut first,
                &mut second,
                &mut uv,
            );
            assert_eq!(first, &expected[base..base + width]);
            assert_eq!(second, &expected[base + width..base + 2 * width]);
            assert_eq!(uv, &expected[chroma..chroma + width]);
        }
    }
}

#[test]
fn flat_extremes_and_mixed_chroma_keep_their_rounding_and_ignore_alpha() {
    for pixel in [
        [0, 0, 0, 255],
        [255, 255, 255, 0],
        [255, 0, 0, 128],
        [0, 255, 0, 7],
        [0, 0, 255, 0],
    ] {
        let pixels = pixel.repeat(32);
        let mut expected = [0; 48];
        reference(&pixels, 16, 2, &mut expected);
        let mut out = [255; 48];
        nv12(&pixels, 16, 2, &mut out).unwrap();
        assert_eq!(out, expected);
    }
    let mut mixed = fixture(18, 4);
    let mut out = [0; 108];
    nv12(&mixed, 18, 4, &mut out).unwrap();
    for p in mixed.as_chunks_mut::<4>().0 {
        p[3] = 255 - p[3];
    }
    let mut alternate = [0; 108];
    nv12(&mixed, 18, 4, &mut alternate).unwrap();
    assert_eq!(out, alternate);
}

#[test]
fn invalid_dimensions_are_rejected_before_writing() {
    let mut out = [99; 6];
    for (w, h) in [
        (0, 0),
        (1, 4),
        (4, 1),
        (usize::MAX, 2),
        (2, usize::MAX),
        (usize::MAX / 2 - 1, 2),
    ] {
        assert!(nv12(&[0; 16], w, h, &mut out).is_err());
    }
    assert!(nv12(&[0; 15], 2, 2, &mut out).is_err());
    assert!(nv12(&[0; 16], 2, 2, &mut out[..5]).is_err());
    assert_eq!(out, [99; 6]);
}

#[test]
fn opaque_apple_rows_skip_padding() {
    let mut row = [71; 12];
    bgra_row(&[1, 2, 3, 0, 4, 5, 6, 192], &mut row[..8]);
    assert_eq!(row, [3, 2, 1, 255, 6, 5, 4, 255, 71, 71, 71, 71]);
}

#[test]
#[ignore = "local CPU comparison, run with optimizations and one test thread"]
fn compare_native_frame_conversion() {
    use std::{hint::black_box, time::Instant};
    #[cfg(target_arch = "x86_64")]
    let avx = std::is_x86_feature_detected!("avx2");
    #[cfg(not(target_arch = "x86_64"))]
    let avx = false;
    for (w, h) in [
        (960, 540),
        (540, 960),
        (1280, 720),
        (720, 1280),
        (1920, 1080),
        (1080, 1920),
    ] {
        let pixels = fixture(w, h);
        let mut old = vec![0; w * h * 3 / 2];
        let mut new = old.clone();
        reference(&pixels, w, h, &mut old);
        nv12(&pixels, w, h, &mut new).unwrap();
        assert!(old == new);
        let mut times = [Vec::with_capacity(41), Vec::with_capacity(41)];
        for i in 0..41 {
            for j in [i % 2, 1 - i % 2] {
                let t = Instant::now();
                if j == 0 {
                    reference(black_box(&pixels), w, h, black_box(&mut old));
                } else {
                    nv12(black_box(&pixels), w, h, black_box(&mut new)).unwrap();
                }
                times[j].push(t.elapsed().as_nanos());
            }
        }
        assert!(old == new);
        for t in &mut times {
            t.sort_unstable();
        }
        println!(
            "NV12 {w}x{h} avx2={avx} old_ns={} old_p95_ns={} new_ns={} new_p95_ns={} bytes={}",
            times[0][20],
            times[0][38],
            times[1][20],
            times[1][38],
            old.len()
        );
    }
}

#[test]
fn nv12_pairs_respect_independent_plane_pitches_and_offsets() {
    for (w, h) in [
        (2, 2),
        (6, 4),
        (18, 36),
        (540, 960),
        (960, 540),
        (720, 1280),
        (1280, 720),
        (1080, 1920),
        (1920, 1080),
    ] {
        let input = fixture(w, h);
        let mut expected = vec![0; w * h * 3 / 2];
        reference(&input, w, h, &mut expected);
        let (yp, cp) = (w + 13, w + 23);
        let mut y = vec![0xad; 5 + yp * h];
        let mut c = vec![0x73; 9 + cp * h / 2];
        for (i, src) in input.chunks_exact(8 * w).enumerate() {
            let (upper, lower) = y[5 + i * 2 * yp..].split_at_mut(yp);
            nv12_pair(
                src,
                &mut upper[..w],
                &mut lower[..w],
                &mut c[9 + i * cp..][..w],
            )
            .unwrap();
        }
        assert_eq!(&y[..5], &[0xad; 5]);
        assert_eq!(&c[..9], &[0x73; 9]);
        for (plane, stride, ref_rows, pad) in [
            (&y[5..], yp, &expected[..w * h], 0xad),
            (&c[9..], cp, &expected[w * h..], 0x73),
        ] {
            for (row, reference) in plane.chunks_exact(stride).zip(ref_rows.chunks_exact(w)) {
                assert_eq!(&row[..w], reference);
                assert!(row[w..].iter().all(|v| *v == pad));
            }
        }
    }
}

#[test]
fn nv12_pair_invalid_layout_is_atomic() {
    for (input, first, second, uv) in [
        (0, 0, 0, 0),
        (24, 3, 3, 3),
        (31, 4, 4, 4),
        (32, 4, 2, 4),
        (32, 4, 4, 2),
        (32, 2, 4, 4),
    ] {
        let mut a = [13; 4];
        let mut b = [14; 4];
        let mut c = [15; 4];
        assert!(
            nv12_pair(
                &[0; 32][..input],
                &mut a[..first],
                &mut b[..second],
                &mut c[..uv]
            )
            .is_err()
        );
        assert_eq!((a, b, c), ([13; 4], [14; 4], [15; 4]));
    }
}

// Compare the exact vector block against the scalar formula on the target.
// Sweep arbitrary alpha and nonuniform 2x2 cells, including rounding ties.
#[cfg(all(target_os = "macos", target_arch = "aarch64", target_feature = "neon"))]
#[test]
fn neon_cells_match_reference_at_every_lane() {
    let input = fixture(8, 8192);
    let mut expected = [0; 24];
    let mut actual = [0; 24];
    for pair in input.as_chunks::<64>().0 {
        reference(pair, 8, 2, &mut expected);
        let (a, b) = pair.split_at(32);
        let [above, below, uv] = actual.as_chunks_mut::<8>().0 else {
            unreachable!()
        };
        neon::rows(a, b, above, below, uv);
        assert_eq!(actual, expected);
    }
}

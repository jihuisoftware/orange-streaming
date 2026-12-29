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

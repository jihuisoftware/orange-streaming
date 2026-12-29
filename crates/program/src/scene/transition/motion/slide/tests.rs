use super::*;
use crate::{scene::transition::Transition, video::Rate};

#[test]
fn only_the_upper_sheet_translates_and_casts_a_soft_shadow() {
    use Effect::*;
    let mut cases = 0;
    for effect in Effect::ALL.into_iter().filter(|e| e.is_slide()) {
        cases += 1;
        let (x_axis, positive, cover) = match effect {
            CoverLeft => (true, false, true),
            CoverRight => (true, true, true),
            CoverUp => (false, false, true),
            CoverDown => (false, true, true),
            RevealLeft => (true, false, false),
            RevealRight => (true, true, false),
            RevealUp => (false, false, false),
            RevealDown => (false, true, false),
            _ => unreachable!(),
        };
        let tr = Transition {
            effect,
            duration_ms: 800,
        };
        for (w, h) in [(1, 7), (7, 1), (19, 8), (8, 19), (144, 97), (97, 144)] {
            let field = |tag| {
                (0..w * h)
                    .flat_map(|i| [tag, (i % w) as u8, (i / w) as u8, 255])
                    .collect::<Vec<_>>()
            };
            let old = field(200);
            let new = field(80);
            let span = if x_axis { w } else { h };
            let radius = w.min(h) / 24;
            for rate in [Rate::Fps25, Rate::Fps30] {
                let steps = tr.samples() / rate.samples() as u64;
                for n in 0..=steps {
                    let mut dst = new.clone();
                    tr.paint_at(n * rate.samples() as u64, w, &old, &mut dst, rate);
                    let t = n as f64 / steps as f64;
                    let moved = (span as f64 * t * t * (3. - 2. * t) + 1e-9).round() as usize;
                    for (i, pixel) in dst.as_chunks::<4>().0.iter().enumerate() {
                        let (x, y) = (i % w, i / w);
                        let p = if x_axis { x } else { y };
                        let along = if positive { p } else { span - 1 - p };
                        let incoming = along < moved;
                        let upper = incoming == cover;
                        let src = if !upper {
                            p
                        } else if positive {
                            (p + span - moved) % span
                        } else {
                            (p + moved) % span
                        };
                        let (sx, sy) = if x_axis { (src, y) } else { (x, src) };
                        let source = if incoming { &new } else { &old };
                        let mut expected = source.as_chunks::<4>().0[sy * w + sx];
                        if !upper && radius > 0 {
                            let dist = if incoming {
                                moved - 1 - along
                            } else {
                                along - moved
                            };
                            let fade = (moved.min(span - moved).min(radius) as f64) / radius as f64;
                            let shadow =
                                56. * fade * (1. - dist as f64 / radius as f64).max(0.).powi(2);
                            for channel in &mut expected[..3] {
                                *channel = (f64::from(*channel) * (1. - shadow.round() / 256.))
                                    .round() as u8;
                            }
                        }
                        assert_eq!(
                            pixel.as_slice(),
                            expected,
                            "{effect:?} {w}x{h} frame {n} ({x},{y})"
                        );
                    }
                }
            }
        }
    }
    assert_eq!(cases, 8);
}

#[test]
fn maximum_shadow_radius_is_bounded_and_preserves_the_upper_image() {
    let slide = Slide::new(Effect::CoverRight, 4320, 1000, 1000);
    assert_eq!(slide.radius, 96);
    assert_eq!(slide.gains[0], 200);
    assert_eq!(slide.gains[95], 256);
    assert!(slide.gains.windows(2).all(|p| p[0] <= p[1]));
}

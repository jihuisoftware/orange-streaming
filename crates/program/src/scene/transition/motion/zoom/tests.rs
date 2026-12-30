use super::*;
use crate::{scene::transition::Transition, video::Rate};

const EFFECTS: [Effect; 4] = [
    Effect::GrowBottomLeft,
    Effect::ShrinkBottomLeft,
    Effect::GrowBottomRight,
    Effect::ShrinkBottomRight,
];

fn picture(w: usize, h: usize, seed: usize) -> Vec<u8> {
    (0..w * h)
        .flat_map(|i| {
            [
                (i * 31 + seed) as u8,
                (i / w * 43 + seed) as u8,
                (i % w * 71 + seed) as u8,
                255,
            ]
        })
        .collect()
}

#[test]
fn both_rates_match_an_independent_out_of_place_bilinear_reference() {
    for (w, h) in [
        (1, 1),
        (1, 11),
        (12, 1),
        (3, 7),
        (17, 8),
        (21, 37),
        (32, 18),
    ] {
        let a = picture(w, h, 137);
        let b = picture(w, h, 17);
        for rate in [Rate::Fps25, Rate::Fps30] {
            for (i, effect) in EFFECTS.into_iter().enumerate() {
                let tr = Transition {
                    effect,
                    duration_ms: 800,
                };
                let mut frame = 0;
                loop {
                    let at = frame * rate.samples() as u64;
                    let mut out = b.clone();
                    tr.paint_at(at, w, &a, &mut out, rate);
                    let t = (at as f64 / tr.samples() as f64).min(1.);
                    let eased = t * t * (3. - 2. * t);
                    let grow = i % 2 == 0;
                    let right = i >= 2;
                    let factor = if grow { eased } else { 1. - eased };
                    let extent = |n: usize| (factor * n as f64).round() as usize;
                    let (pw, ph) = (extent(w), extent(h));
                    let x0 = if right { w - pw } else { 0 };
                    let y0 = h - ph;
                    let (fg, bg) = if grow { (&b, &a) } else { (&a, &b) };
                    for y in 0..h {
                        for x in 0..w {
                            let dst = (y * w + x) * 4;
                            if y < y0 || !(x0..x0 + pw).contains(&x) {
                                assert_eq!(out[dst..dst + 4], bg[dst..dst + 4]);
                                continue;
                            }
                            let sx = ((x - x0) as f64 + 0.5) * w as f64 / pw as f64 - 0.5;
                            let sy = ((y - y0) as f64 + 0.5) * h as f64 / ph as f64 - 0.5;
                            for c in 0..3 {
                                let px = |x: usize, y: usize| {
                                    f64::from(fg[(y.min(h - 1) * w + x.min(w - 1)) * 4 + c])
                                };
                                let row = |r| {
                                    px(sx as usize, r) * (1. - sx.fract())
                                        + px(sx as usize + 1, r) * sx.fract()
                                };
                                let expected = row(sy as usize) * (1. - sy.fract())
                                    + row(sy as usize + 1) * sy.fract();
                                assert!(
                                    (f64::from(out[dst + c]) - expected).abs() <= 2.01,
                                    "{effect:?} {frame} ({x},{y})"
                                );
                            }
                            assert_eq!(out[dst + 3], 255);
                        }
                    }
                    if at >= tr.samples() {
                        break;
                    }
                    frame += 1;
                }
            }
        }
    }
}

#[test]
fn shadow_stays_on_the_lower_picture_and_reverse_travel_is_exact() {
    for (w, h) in [(320, 180), (180, 320)] {
        let old = [200, 160, 120, 255].repeat(w * h);
        let incoming = picture(w, h, 40);
        for pair in EFFECTS.as_chunks::<2>().0 {
            let grow = Transition {
                effect: pair[0],
                duration_ms: 800,
            };
            let shrink = Transition {
                effect: pair[1],
                ..grow
            };
            for at in [0, 1920, 16000, 19200, 35840, 38400] {
                let mut forward = incoming.clone();
                grow.paint(at, w, &old, &mut forward);
                let mut backward = old.clone();
                shrink.paint(grow.samples() - at, w, &incoming, &mut backward);
                assert_eq!(forward, backward);
                if at == 19200 {
                    let edge = if pair[0] == Effect::GrowBottomLeft {
                        w / 2
                    } else {
                        w / 2 - 1
                    };
                    let p = |x: usize, y: usize| &forward[(y * w + x) * 4..][..4];
                    assert!(p(edge, h - 1)[0] < 200);
                    assert_eq!(p(edge, h - 1)[3], 255);
                    assert_eq!(p(edge, 0), [200, 160, 120, 255]);
                    assert!(p(w / 2, h / 2 - 1)[0] < 200);
                }
            }
        }
    }
}

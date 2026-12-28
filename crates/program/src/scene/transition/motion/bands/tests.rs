use super::{Effect, Palette};
use crate::{scene::transition::Transition, video::Rate};

const COLORS: Palette = Palette {
    main: [253, 0, 4],
    accent: [2, 241, 0],
};
const BLUE: [u8; 4] = [0, 0, 231, 255];
const DARK: [u8; 4] = [15, 20, 30, 255];

// Integrate pixel coverage directly from the continuous half-planes. This
// check is independent of the renderer's integer scanline implementation.
fn coverage(effect: Effect, size: (usize, usize), xy: (usize, usize), position: f64) -> f64 {
    let (w, h) = (size.0 as f64, size.1 as f64);
    let (x, y) = (xy.0 as f64, xy.1 as f64 + 0.5);
    let left = if matches!(effect, Effect::DiamondOpen(_)) {
        let radius = ((w + h) * position / 2.0 - (y - h / 2.0).abs()).max(0.0);
        return ((x + 1.).min(w / 2. + radius) - x.max(w / 2. - radius)).max(0.);
    } else if matches!(effect, Effect::SweepLeft(_)) {
        w - x - 1.
    } else {
        x
    };
    ((w + h / 4.) * position - y / 4. - left).clamp(0., 1.)
}

#[test]
fn every_frame_matches_independent_pixel_coverage_on_odd_even_and_tiny_canvases() {
    for size in [(23, 12), (12, 23), (6, 9), (4, 2), (1, 1), (1, 13), (7, 1)] {
        let (w, h) = size;
        let old = DARK.repeat(w * h);
        for effect in [
            Effect::SweepRight(COLORS),
            Effect::SweepLeft(COLORS),
            Effect::DiamondOpen(COLORS),
        ] {
            let spec = Transition {
                effect,
                duration_ms: 520,
            };
            for rate in [Rate::Fps25, Rate::Fps30] {
                for frame in 0..=spec.samples().div_ceil(rate.samples() as u64) {
                    let at = frame * rate.samples() as u64;
                    let t = (at as f64 / spec.samples() as f64).min(1.);
                    let front = 1.25 * t * t * (3. - 2. * t);
                    let mut pixels = BLUE.repeat(w * h);
                    spec.paint_at(at, w, &old, &mut pixels, rate);
                    for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                        let cover = |end| coverage(effect, size, (i % w, i / w), end);
                        let (a, b, c) = (cover(front), cover(front - 0.0625), cover(front - 0.25));
                        for k in 0..3 {
                            let expected = f64::from(DARK[k]) * (1. - a)
                                + f64::from(COLORS.accent[k]) * (a - b)
                                + f64::from(COLORS.main[k]) * (b - c)
                                + f64::from(BLUE[k]) * c;
                            assert!(
                                (expected - f64::from(pixel[k])).abs() <= 1.6,
                                "{size:?}, {frame} {rate:?} {effect:?}, pixel {i} channel {k} expected {expected} got {pixel:?}"
                            );
                        }
                        assert_eq!(pixel[3], 255);
                    }
                }
            }
        }
    }
}

#[test]
fn mirrors_preserve_the_original_texture_and_never_move_the_image() {
    fn mirror(frame: &[u8], w: usize) -> Vec<u8> {
        frame
            .chunks_exact(w * 4)
            .flat_map(|row| row.as_chunks::<4>().0.iter().rev().flatten().copied())
            .collect()
    }
    let (w, h) = (83, 47);
    let image = |tag| {
        (0..w * h)
            .flat_map(|i| [i as u8, (i / w) as u8, tag, 255])
            .collect::<Vec<_>>()
    };
    let (old, new) = (image(34), image(252));
    for tick in 0..=25 {
        let mut a = new.clone();
        let mut b = mirror(&new, w);
        let effect = Effect::SweepRight(COLORS);
        Transition {
            effect,
            duration_ms: 1000,
        }
        .paint(tick * 1920, w, &old, &mut a);
        Transition {
            effect: Effect::SweepLeft(COLORS),
            duration_ms: 1000,
        }
        .paint(tick * 1920, w, &mirror(&old, w), &mut b);
        assert_eq!(a, mirror(&b, w));
        if tick == 0 {
            assert_eq!(a, old);
        }
        if tick == 25 {
            assert_eq!(a, new);
        }
    }
}

#[test]
fn custom_fade_hits_exact_rgb_on_one_real_frame_at_every_supported_duration() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        for n in 3..=50 {
            let spec = Transition {
                effect: Effect::FadeColor(COLORS.main),
                duration_ms: n * 40,
            };
            let mut found = vec![];
            for frame in 0..=spec.samples().div_ceil(rate.samples() as u64) {
                let mut pixel = BLUE;
                spec.paint_at(frame * rate.samples() as u64, 1, &DARK, &mut pixel, rate);
                if pixel[..3] == COLORS.main {
                    found.push(frame);
                }
                assert_eq!(pixel[3], 255);
            }
            assert_eq!(
                found,
                [(spec.samples() / 2).div_ceil(rate.samples() as u64)]
            );
        }
    }
}

#[test]
fn palette_wire_format_is_strict_and_old_names_stay_stable() {
    use serde_json::json;
    assert_eq!(
        serde_json::to_value(Effect::FadeWhite).unwrap(),
        json!("fade_white")
    );
    assert_eq!(
        serde_json::to_value(Effect::SweepLeft(COLORS)).unwrap(),
        json!({"sweep_left":{"main":[253,0,4],"accent":[2,241,0]}})
    );
    for invalid in [
        json!({"fade_color":[0,0,300]}),
        json!({"sweep_left":{"main":[1,2,3]}}),
        json!({"sweep_right":{"main":[1,2,3],"accent":[3,4,5],"path":"arbitrary"}}),
        json!({"diamond_open":{"main":[1,2,3,4],"accent":[3,4,5]}}),
        json!({"fade_color":[0.3,2,3]}),
        json!("sweep_left"),
    ] {
        assert!(serde_json::from_value::<Effect>(invalid).is_err());
    }
}

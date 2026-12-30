//! Spatial transitions on already composited, opaque RGBA frames. Use
//! overlapping moves within the incoming image so no third image is needed.
use super::Effect;
mod bands;
mod slide;
mod zoom;

// Integer smoothstep. Evaluate once per frame using the programme clock.
const SCALE: u64 = 1 << 16;
fn eased(elapsed: u64, duration: u64) -> u64 {
    let (t, d) = (elapsed as u128, duration as u128);
    let cube = d * d * d;
    ((t * t * (3 * d - 2 * t) * SCALE as u128 + cube / 2) / cube) as u64
}

fn distance(span: usize, amount: u64) -> usize {
    ((span as u64 * amount + SCALE / 2) / SCALE) as usize
}

fn push(old: &[u8], new: &mut [u8], offset: usize, forward: bool) {
    let remaining = new.len() - offset;
    if forward {
        new.copy_within(remaining.., 0);
        new[offset..].copy_from_slice(&old[..remaining]);
    } else {
        new.copy_within(..offset, remaining);
        new[..remaining].copy_from_slice(&old[offset..]);
    }
}

// Both curtains and irises reveal one centered span per scanline.
// Opening retains the two outer edges, closing retains the center.
fn reveal(old: &[u8], new: &mut [u8], left: usize, right: usize, opening: bool) {
    if opening {
        new[..left].copy_from_slice(&old[..left]);
        new[right..].copy_from_slice(&old[right..]);
    } else {
        new[left..right].copy_from_slice(&old[left..right]);
    }
}

pub(super) fn paint(
    effect: Effect,
    elapsed: u64,
    duration: u64,
    width: usize,
    old: &[u8],
    new: &mut [u8],
) {
    if elapsed == 0 {
        new.copy_from_slice(old);
        return;
    }
    let stride = width * 4;
    let height = new.len() / stride;
    let amount = eased(elapsed, duration);
    match effect {
        Effect::WipeDown | Effect::WipeUp => {
            let cut = stride * (height as u64 * elapsed / duration) as usize;
            let range = if effect == Effect::WipeDown {
                cut..new.len()
            } else {
                0..new.len() - cut
            };
            new[range.clone()].copy_from_slice(&old[range]);
        }
        Effect::PushUp | Effect::PushDown => push(
            old,
            new,
            distance(height, amount) * stride,
            effect == Effect::PushDown,
        ),
        Effect::PushLeft | Effect::PushRight => {
            let offset = distance(width, amount) * 4;
            for (a, b) in old.chunks_exact(stride).zip(new.chunks_exact_mut(stride)) {
                push(a, b, offset, effect == Effect::PushRight);
            }
        }
        Effect::SplitOpen | Effect::SplitClose => {
            let opening = effect == Effect::SplitOpen;
            let span = distance(width, if opening { amount } else { SCALE - amount });
            let left = (width - span) / 2;
            for (a, b) in old.chunks_exact(stride).zip(new.chunks_exact_mut(stride)) {
                reveal(a, b, 4 * left, 4 * (left + span), opening);
            }
        }
        Effect::IrisOpen | Effect::IrisClose => {
            let opening = effect == Effect::IrisOpen;
            let t = if opening { amount } else { SCALE - amount };
            // Work in half-pixels. Actual canvas coordinates keep the
            // radius circular in portrait and landscape, even on odd rows.
            let r2 = ((width * width + height * height) as u64 * t * t / (SCALE * SCALE)) as usize;
            for (y, (a, b)) in old
                .chunks_exact(stride)
                .zip(new.chunks_exact_mut(stride))
                .enumerate()
            {
                let dy = (2 * y + 1).abs_diff(height);
                if dy * dy > r2 || t == 0 {
                    if opening {
                        b.copy_from_slice(a);
                    }
                    continue;
                }
                let dx = (r2 - dy * dy).isqrt();
                let left = (width - 1).saturating_sub(dx).div_ceil(2);
                reveal(a, b, 4 * left, 4 * (width - left), opening);
            }
        }
        Effect::SweepLeft(p) | Effect::SweepRight(p) | Effect::DiamondOpen(p) => {
            bands::paint(effect, p, amount, width, old, new);
        }
        e if e.is_zoom() => zoom::paint(e, amount, width, old, new),
        e if e.is_slide() => slide::paint(e, amount, width, old, new),
        _ => unreachable!("non-spatial transition"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{scene::transition::Transition, video::Rate};

    // Encode coordinates in both images. A solid frame can't distinguish
    // a translating canvas from a wipe, or reveal a reversed incoming crop.
    #[test]
    fn pushes_translate_both_images_in_every_direction_without_seams() {
        for (w, h) in [(19, 8), (8, 19), (1, 7), (7, 1)] {
            let image = |tag| {
                (0..w * h)
                    .flat_map(|i| [tag, (i % w) as u8, (i / w) as u8, 255])
                    .collect::<Vec<u8>>()
            };
            let old = image(1);
            let incoming = image(2);
            for (effect, horizontal, forward) in [
                (Effect::PushLeft, true, false),
                (Effect::PushRight, true, true),
                (Effect::PushUp, false, false),
                (Effect::PushDown, false, true),
            ] {
                let spec = Transition {
                    effect,
                    duration_ms: 800,
                };
                for n in 0..=20 {
                    let time = n as f64 / 20.;
                    let span = if horizontal { w } else { h };
                    let movement = (span as f64 * time * time * (3. - 2. * time)).round() as usize;
                    let mut pixels = incoming.clone();
                    spec.paint(n * 1920, w, &old, &mut pixels);
                    for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                        let (x, y) = (i % w, i / w);
                        let pos = if horizontal { x } else { y };
                        let (tag, source) = if forward {
                            (
                                if pos < movement { 2 } else { 1 },
                                (pos + span - movement) % span,
                            )
                        } else {
                            (
                                if pos + movement >= span { 2 } else { 1 },
                                (pos + movement) % span,
                            )
                        };
                        let (sx, sy) = if horizontal { (source, y) } else { (x, source) };
                        assert_eq!(
                            *pixel,
                            [tag, sx as u8, sy as u8, 255],
                            "{effect:?}, frame {n}, {w}x{h}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn spatial_reveals_are_monotonic_in_both_orientations() {
        for (w, h) in [(48, 27), (27, 48), (19, 19), (1, 1)] {
            let a = [10, 20, 30, 255].repeat(w * h);
            let b = [40, 50, 60, 255].repeat(w * h);
            for effect in [
                Effect::WipeDown,
                Effect::WipeUp,
                Effect::SplitOpen,
                Effect::SplitClose,
                Effect::IrisOpen,
                Effect::IrisClose,
            ] {
                let spec = Transition {
                    effect,
                    duration_ms: 1200,
                };
                let mut last = a.clone();
                for frame in 0..=36 {
                    let mut pixels = b.clone();
                    spec.paint_at(frame * 1600, w, &a, &mut pixels, Rate::Fps30);
                    for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                        assert!(*pixel == [10, 20, 30, 255] || *pixel == [40, 50, 60, 255]);
                        assert!(
                            pixel[0] >= last[4 * i],
                            "{effect:?} regressed at {i} on frame {frame}"
                        );
                        if matches!(effect, Effect::IrisOpen | Effect::IrisClose) && frame == 18 {
                            let x = (2 * (i % w) + 1).abs_diff(w);
                            let y = (2 * (i / w) + 1).abs_diff(h);
                            let inside = 4 * (x * x + y * y) <= w * w + h * h;
                            assert_eq!(pixel[0] == 40, inside == (effect == Effect::IrisOpen));
                        }
                    }
                    last = pixels;
                }
                assert_eq!(last, b);
            }
        }
    }

    #[test]
    fn every_length_hits_the_white_frame_at_both_rates() {
        for rate in [Rate::Fps25, Rate::Fps30] {
            for n in 3..=50 {
                let spec = Transition {
                    effect: Effect::FadeWhite,
                    duration_ms: n * 40,
                };
                let mut whites = 0;
                for frame in 0..=spec.samples().div_ceil(rate.samples() as u64) {
                    let mut pixel = [50, 75, 90, 255];
                    spec.paint_at(
                        frame * rate.samples() as u64,
                        1,
                        &[110, 30, 10, 255],
                        &mut pixel,
                        rate,
                    );
                    whites += u8::from(pixel == [255; 4]);
                    assert_eq!(pixel[3], 255);
                }
                assert_eq!(whites, 1, "{n} {rate:?}");
            }
        }
    }

    #[test]
    fn every_preset_round_trips_and_keeps_shared_audio_at_unity() {
        let mut names = std::collections::HashSet::new();
        for effect in Effect::ALL {
            let preset = Transition {
                effect,
                duration_ms: if effect == Effect::Cut { 0 } else { 600 },
            };
            assert!(names.insert(effect.label()));
            let wire = serde_json::to_string(&preset).unwrap();
            assert_eq!(serde_json::from_str::<Transition>(&wire).unwrap(), preset);
            for at in [
                0,
                1600,
                preset.samples() / 2,
                preset.samples().saturating_sub(1),
            ] {
                let mut pcm = [-73145; 1920];
                preset.mix(at, &[-73145; 1920], &mut pcm);
                assert_eq!(pcm, [-73145; 1920]);
            }
        }
    }
}

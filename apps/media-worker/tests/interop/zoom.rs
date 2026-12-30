//! Compare the actual H.264 receiver pixels to continuous corner geometry.
//! Sample in screen coordinates, independent of the worker's pixel mapping.
use super::*;

pub(super) fn colour_at(
    effect: Effect,
    u: f64,
    v: f64,
    t: f64,
    n: usize,
) -> Option<([f64; 3], usize)> {
    use Effect::*;
    let (grow, right) = match effect {
        GrowBottomLeft => (true, false),
        ShrinkBottomLeft => (false, false),
        GrowBottomRight => (true, true),
        ShrinkBottomRight => (false, true),
        _ => unreachable!(),
    };
    let scale = if grow { t } else { 1. - t };
    let edge = if right { 1. - u } else { u };
    let bottom = 1. - v;
    let inside = edge < scale && bottom < scale;
    // The codec, area downsample and the contact shadow can affect both
    // sides of a boundary. Keep a fixed margin in output coordinates.
    if t > 0. && t < 1. && (edge.max(bottom) - scale).abs() < 0.05 {
        return None;
    }
    let (x, y) = if inside {
        (u - if right { 1. - scale } else { 0. }, v - (1. - scale))
    } else {
        (u, v)
    };
    let half = if inside { scale / 2. } else { 0.5 };
    if (x - half).abs() < 0.035 || (y - half).abs() < 0.035 {
        return None;
    }
    let quadrant = usize::from(x > half) + 2 * usize::from(y > half);
    let incoming = inside == grow;
    let source = (n + usize::from(incoming)) % 2;
    Some((
        slides::QUADS[source][quadrant].map(f64::from),
        if incoming { 3 } else { 0 },
    ))
}

#[test]
#[ignore = "packaged worker, FFmpeg, two RTMP receivers and a portrait recording"]
fn four_corner_zooms_scale_the_complete_foreground_at_both_rates() {
    let effects = Effect::ALL
        .into_iter()
        .filter(|e| e.is_zoom())
        .collect::<Vec<_>>();
    assert_eq!(effects.len(), 4);
    for rate in [Rate::Fps25, Rate::Fps30] {
        exercise(&effects, rate);
    }
}

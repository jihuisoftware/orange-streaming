//! Independently track both the moving and the stationary scene. With
//! solid colours alone a push or a wipe could pass for a slide.
use super::*;
use orange_program::scene::Rect;

pub(super) const QUADS: [[[u8; 3]; 4]; 2] = [
    [
        [212, 36, 41],
        [211, 162, 53],
        [196, 81, 149],
        [166, 208, 117],
    ],
    [[28, 59, 181], [83, 174, 206], [37, 166, 93], [106, 59, 148]],
];

pub(super) fn markers(scene: &mut Scene, index: usize) {
    for (i, rgb) in QUADS[index].into_iter().enumerate() {
        scene.add(Input::Solid { rgb }).unwrap();
        let layer = scene.layers.last_mut().unwrap();
        let bounds = Rect {
            x: 500 * (i % 2) as u16,
            y: 500 * (i / 2) as u16,
            w: 500,
            h: 500,
        };
        layer.landscape.bounds = bounds;
        layer.portrait.bounds = bounds;
    }
}

// Work in continuous screen coordinates. The rasterizer uses integer
// offsets and an in-place copy. Omit cells near resampling and shadow edges.
pub(super) fn colour_at(
    effect: Effect,
    u: f64,
    v: f64,
    t: f64,
    n: usize,
) -> Option<([f64; 3], usize)> {
    use Effect::*;
    let (dx, dy, cover) = match effect {
        CoverLeft => (-1., 0., true),
        CoverRight => (1., 0., true),
        CoverUp => (0., -1., true),
        CoverDown => (0., 1., true),
        RevealLeft => (-1., 0., false),
        RevealRight => (1., 0., false),
        RevealUp => (0., -1., false),
        RevealDown => (0., 1., false),
        _ => unreachable!(),
    };
    let progress = if cover { t - 1. } else { t };
    let x = u - dx * progress;
    let y = v - dy * progress;
    let on_sheet = (0.0..1.0).contains(&x) && (0.0..1.0).contains(&y);
    let across = if dx == 0. { y } else { x };
    if t > 0. && t < 1. && (across.abs() < 0.06 || (across - 1.).abs() < 0.06) {
        return None;
    }
    let (sx, sy) = if on_sheet { (x, y) } else { (u, v) };
    if (sx - 0.5).abs() < 0.04 || (sy - 0.5).abs() < 0.04 {
        return None;
    }
    let incoming = on_sheet == cover;
    let source = (n + usize::from(incoming)) % 2;
    let quad = usize::from(sx > 0.5) + 2 * usize::from(sy > 0.5);
    Some((
        QUADS[source][quad].map(f64::from),
        if incoming { 3 } else { 0 },
    ))
}

#[test]
#[ignore = "packaged worker, FFmpeg, local recording and two receivers"]
fn sliding_layers_keep_the_underlying_scene_in_place_at_both_rates() {
    let effects = Effect::ALL
        .into_iter()
        .filter(|e| e.is_slide())
        .collect::<Vec<_>>();
    assert_eq!(effects.len(), 8);
    for rate in [Rate::Fps25, Rate::Fps30] {
        exercise(&effects, rate);
    }
}

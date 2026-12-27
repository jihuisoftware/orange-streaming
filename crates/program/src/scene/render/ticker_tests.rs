use super::*;
use crate::{
    scene::{
        Rect,
        motion::{Interpolation, Key, Repeat},
        ticker::{Direction, Ticker},
    },
    video::Resolution,
};

fn scene() -> Scene {
    let mut s = Scene::new(1, "Broadcast".into());
    s.background = [2, 3, 4];
    s.add(Input::Text {
        text: "直播 LIVE".into(),
        rgb: [255; 3],
        size: 52,
    })
    .unwrap();
    let layer = &mut s.layers[0];
    layer.ticker = Some(Ticker {
        from_edge: true,
        repeat: false,
        speed: 240,
        ..Default::default()
    });
    for view in [&mut layer.landscape, &mut layer.portrait] {
        view.bounds = Rect {
            x: 20,
            y: 200,
            w: 500,
            h: 170,
        };
        view.effects.border = 47;
        view.effects.radius = 22;
    }
    s
}

#[test]
fn ticker_hides_plate_and_border_on_the_exact_sample_and_rewinds() {
    let s = scene();
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        let l = &s.layers[0];
        let ms = l
            .ticker
            .unwrap()
            .first_pass_ms(
                "直播 LIVE",
                52,
                canvas,
                l.layout(canvas).bounds,
                Resolution::P720,
            )
            .unwrap();
        let mut c = Compositor::prepare(&s, canvas, true).unwrap();
        let mut pixels = c.cache.clone();
        let start = pixels.clone();
        let empty = |p: &[u8]| {
            p.as_chunks::<4>()
                .0
                .iter()
                .all(|rgba| *rgba == [2, 3, 4, 255])
        };
        assert!(!empty(&start));
        // At 240 px/s each whole pixel takes exactly 200 samples.
        // The timeline rounds the final step up to the next millisecond.
        let hi = u64::from(ms) * 48 / 200 * 200;
        for (time, hidden) in [
            (hi - 1, false),
            (hi, true),
            (u64::MAX, true),
            (hi - 1, false),
            (0, false),
        ] {
            c.render_scene(
                13_824_000,
                Clock::Inspect(time),
                &mut pixels,
                &Frames::new(),
                |_| unreachable!(),
            );
            assert_eq!(empty(&pixels), hidden);
        }
        assert!(pixels == start);
    }
}

#[test]
fn ticker_partial_repaint_matches_full_composition_through_effects_overlays_and_motion() {
    let mut s = scene();
    s.add(Input::Text {
        text: "Welcome".into(),
        rgb: [212, 83, 41],
        size: 36,
    })
    .unwrap();
    s.layers[1].ticker = Some(Ticker {
        background: None,
        direction: Direction::Right,
        ..Default::default()
    });
    s.layers[1].landscape.effects.rotation = Rotation::Right;
    s.layers[1].landscape.bounds = Rect {
        x: 100,
        y: 80,
        w: 180,
        h: 430,
    };
    s.layers[1].portrait.effects.mirror = true;
    s.layers[0].motion.portrait = Some(Box::new(Track {
        start_opacity: 100,
        repeat: Repeat::Once,
        keys: vec![Key {
            at_ms: 440,
            bounds: Rect {
                x: 300,
                y: 190,
                w: 420,
                h: 135,
            },
            opacity: 55,
            interpolation: Interpolation::Linear,
        }],
    }));
    s.add(Input::Solid { rgb: [11, 78, 34] }).unwrap();
    s.layers[2].landscape.opacity = 30;
    s.layers[2].portrait.opacity = 30;
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        let mut c = Compositor::prepare(&s, canvas, true).unwrap();
        let mut pixels = c.cache.clone();
        for sample in [1, 9600, 24000, 48000, 48001, 144000, 480000, 0, 0] {
            c.render(sample, &mut pixels);
            c.update(sample, true);
            assert!(c.cache == pixels, "{canvas:?} {sample}");
        }
    }
}

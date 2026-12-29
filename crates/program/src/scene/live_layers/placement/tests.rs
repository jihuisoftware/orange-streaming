use super::*;
use crate::scene::{
    Compositor, Input, Scene,
    capture::Frames,
    live_layers::Fade,
    motion::{Clock, Repeat, Track},
};
use std::sync::Arc;

const SMALL: Rect = Rect {
    x: 650,
    y: 50,
    w: 300,
    h: 300,
};

#[test]
fn live_placement_checks_edges_view_uniqueness_and_wire_scope() {
    let mut change = Change {
        layer: 1,
        canvas: Canvas::Landscape,
        goal: Goal::Fixed { bounds: SMALL },
    };
    assert!(valid(&[change], MAX_MS));
    assert!(!valid(&[change], MAX_MS + 1));
    assert!(!valid(&[change, change], 0));
    assert!(valid(
        &[
            change,
            Change {
                canvas: Canvas::Portrait,
                ..change
            }
        ],
        0
    ));
    for bounds in [
        Rect { w: 9, ..SMALL },
        Rect { y: 740, ..SMALL },
        Rect {
            x: u16::MAX,
            ..SMALL
        },
    ] {
        change.goal = Goal::Fixed { bounds };
        assert!(!valid(&[change], 0));
    }
    change.goal = Goal::Authored {};
    let mut raw = serde_json::to_value(change).unwrap();
    raw["goal"]["crop"] = serde_json::json!(Rect::FULL);
    assert!(serde_json::from_value::<Change>(raw).is_err());
}

#[test]
fn live_placement_interruption_is_continuous_and_return_tracks_the_current_pose() {
    let edge = Rect {
        x: 990,
        y: 0,
        w: 10,
        h: 10,
    };
    let to = Rect {
        x: 0,
        y: 990,
        w: 10,
        h: 10,
    };
    let m = Move::new(edge, Goal::Fixed { bounds: to }, 1200, 1000);
    assert_eq!(m.at(1200, Rect::FULL), edge);
    for t in (1200..49200).step_by(31) {
        assert!(m.at(t, SMALL).valid());
    }
    assert_eq!(m.at(49200, SMALL), to);
    let at = m.at(25200, SMALL);
    assert_eq!(
        at,
        Rect {
            x: 495,
            y: 495,
            w: 10,
            h: 10
        }
    );
    let r = Move::new(at, Goal::Authored {}, 25200, 500);
    assert_eq!(r.at(25200, Rect::FULL), at);
    assert_eq!(r.remaining(49199), 1);
    assert_eq!(r.at(49200, SMALL), SMALL);
    assert_eq!(r.at(u64::MAX, edge), edge);
}

#[test]
fn live_placement_rebuilds_static_bands_with_effects_and_preserves_clean_recording() {
    let mut scene = Scene::new(1, "Test".into());
    scene.add(Input::Pattern).unwrap();
    scene.add(Input::Solid { rgb: [128, 34, 56] }).unwrap();
    let layer = &mut scene.layers[1];
    layer.overlay = true;
    for canvas in super::super::CANVASES {
        let layout = layer.layout_mut(canvas);
        layout.bounds = SMALL;
        layout.effects.radius = 22;
        layout.effects.border = 25;
        layout.opacity = 65;
    }
    let saved = scene.clone();
    for canvas in super::super::CANVASES {
        let mut c = Compositor::prepare(&scene, canvas, true).unwrap();
        let [w, h] = c.size();
        let mut frame = vec![0; w * h * 4];
        let mut expected = frame.clone();
        let mut clean = frame.clone();
        let m = Move::new(SMALL, Goal::Fixed { bounds: Rect::FULL }, 0, 1000);
        c.place_layer(2, m);
        for t in [0, 24000, 48000, 49920, 72000] {
            c.render(t, &mut frame);
            c.clean_frame(&mut clean);
            let mut copy = scene.clone();
            copy.layers[1].layout_mut(canvas).bounds = m.at(t, SMALL);
            Compositor::prepare(&copy, canvas, true)
                .unwrap()
                .render(t, &mut expected);
            assert!(frame == expected, "stale band at {t}");
            copy.layers.pop();
            Compositor::prepare(&copy, canvas, true)
                .unwrap()
                .render(t, &mut expected);
            assert!(clean == expected, "overlay in clean view at {t}");
        }
    }
    assert_eq!(saved, scene);
}

#[test]
fn live_placement_tracks_transparent_presenter_motion_and_live_opacity() {
    let mut scene = Scene::new(1, "Actor".into());
    scene.background = [0, 0, 0];
    scene
        .add(Input::Avatar {
            digest: "a".repeat(64),
        })
        .unwrap();
    let layer = &mut scene.layers[0];
    layer.motion.landscape = Some(Box::new(Track {
        start_opacity: 100,
        repeat: Repeat::PingPong,
        keys: vec![Key {
            bounds: SMALL,
            opacity: 50,
            at_ms: 1000,
            interpolation: Interpolation::Linear,
        }],
    }));
    let mut c = Compositor::prepare(&scene, Canvas::Landscape, true).unwrap();
    let [w, h] = c.size();
    let mut output = vec![0; w * h * 4];
    let mut frames = Frames::new();
    scene.place_host(
        &mut frames,
        Arc::new(image::RgbaImage::from_pixel(
            16,
            9,
            image::Rgba([200, 0, 0, 128]),
        )),
    );
    c.place_layer(
        1,
        Move::new(Rect::FULL, Goal::Fixed { bounds: Rect::FULL }, 0, 0),
    );
    c.set_layer_fade(1, Fade::default().retarget(0, 50, 0));
    let mut render = |c: &mut Compositor, t| {
        c.render_scene(t, Clock::Running(t), &mut output, &frames, |_| {
            (None, 10_000)
        });
        output[(w * (h / 2) + w / 2) * 4]
    };
    assert_eq!(render(&mut c, 0), 50);
    assert_eq!(render(&mut c, 48000), 25);
    c.place_layer(1, Move::new(Rect::FULL, Goal::Authored {}, 48000, 0));
    assert_eq!(render(&mut c, 48000), 0);
    assert_eq!(render(&mut c, 96000), 50);
}

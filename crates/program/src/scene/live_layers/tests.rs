use super::*;
use crate::scene::{
    Compositor, Rect, Scene,
    capture::Frames,
    media::{Clip, Format, MediaFile},
    motion::{Clock, Interpolation, Key, Repeat, Track},
};
use std::sync::Arc;

#[test]
fn layer_mix_fades_are_absolute_clamped_and_reversible_in_flight() {
    let first = Fade::default().retarget(1920, 0, 1000);
    assert_eq!(first.at(1920), FULL);
    assert_eq!(first.at(1920 + 12000), 7500);
    assert_eq!(first.at(1920 + 48000), 0);
    let reverse = first.retarget(1920 + 12000, 100, 500);
    assert_eq!(reverse.at(13920), 7500);
    assert_eq!(reverse.at(25920), 8750);
    assert_eq!(reverse.at(37920), FULL);
    assert_eq!(reverse.at(u64::MAX), FULL);
    assert_eq!(reverse.reading(37919, 40).remaining_ms, 1);
    let instant = reverse.retarget(28000, 17, 0);
    assert_eq!(instant.at(28000), 1700);
    assert_eq!(instant.reading(28000, 40).original, 40);
}

#[test]
fn layer_mix_wire_rejects_duplicate_missing_overflow_and_extra_fields() {
    let a = Change {
        layer: 1,
        landscape: Some(50),
        portrait: None,
    };
    let mut b = Change {
        layer: 2,
        ..Default::default()
    };
    assert!(valid_batch(&[a], MAX_MS));
    assert!(!valid_batch(&[a], MAX_MS + 1));
    assert!(!valid_batch(&[], 0));
    assert!(!valid_batch(&[a, b], 0));
    b.set(Canvas::Portrait, 0);
    assert!(valid_batch(&[a, b], 0));
    assert!(!valid_batch(&[a, Change { layer: 1, ..b }], 0));
    assert!(!valid_batch(&[Change { layer: 0, ..a }], 0));
    assert!(!valid_batch(
        &[Change {
            portrait: Some(101),
            ..a
        }],
        0
    ));
    let too_many: Vec<_> = (1..=MAX_LAYERS + 1)
        .map(|v| Change {
            layer: v as u32,
            ..a
        })
        .collect();
    assert!(!valid_batch(&too_many, 0));
    let e = Event {
        version: 0,
        revision: 1,
        sample_48k: 0,
        applied: true,
        changes: vec![a, b],
        fade_ms: 220,
    };
    assert!(e.valid());
    let mut doc = serde_json::to_value(e).unwrap();
    doc["changes"][0]["title"] = "should not be stored".into();
    assert!(serde_json::from_value::<Event>(doc).is_err());
}

#[test]
fn layer_mix_composes_with_motion_media_fades_and_unchanged_cached_frames() {
    let mut scene = Scene::new(1, "Test".into());
    scene.background = [0; 3];
    let mut video = Clip::new(MediaFile {
        format: Format::Mp4,
        digest: "a".repeat(64),
    });
    video.stretch = true;
    scene.add(Input::Media { clip: video }).unwrap();
    let layer = &mut scene.layers[0];
    layer.landscape.opacity = 80;
    layer.motion.landscape = Some(Box::new(Track {
        start_opacity: 100,
        repeat: Repeat::Once,
        keys: vec![Key {
            at_ms: 1000,
            bounds: Rect::FULL,
            opacity: 50,
            interpolation: Interpolation::Linear,
        }],
    }));
    let frames = Frames::from([(
        1,
        Arc::new(image::RgbaImage::from_pixel(
            8,
            8,
            image::Rgba([200, 0, 0, 255]),
        )),
    )]);
    let mut c = Compositor::prepare(&scene, Canvas::Landscape, true).unwrap();
    let [w, h] = c.size();
    let mut pixels = vec![0; w * h * 4];
    c.set_layer_fade(1, Fade::default().retarget(0, 0, 1000));
    for (elapsed, red) in [(0, 80), (24000, 30), (48000, 0), (0, 80)] {
        c.render_scene(
            570_000,
            Clock::Running(elapsed),
            &mut pixels,
            &frames,
            |_| (Some(elapsed), 5000),
        );
        assert_eq!(pixels[..4], [red, 0, 0, 255]);
    }
    c.set_layer_fade(1, Fade::default());
    c.render_scene(570_000, Clock::Running(48000), &mut pixels, &frames, |_| {
        (Some(48000), 5000)
    });
    assert_eq!(pixels[..4], [40, 0, 0, 255]);
}

#[test]
fn layer_mix_rebuilds_only_affected_spans_and_clean_output_uses_the_same_levels() {
    let mut scene = Scene::new(1, "Test".into());
    scene.add(Input::Pattern).unwrap();
    scene
        .add(Input::Solid {
            rgb: [131, 92, 201],
        })
        .unwrap();
    scene.add(Input::Solid { rgb: [191, 12, 37] }).unwrap();
    let graphic = &mut scene.layers[2];
    graphic.overlay = true;
    for layout in [&mut graphic.landscape, &mut graphic.portrait] {
        layout.bounds = Rect {
            x: 250,
            y: 310,
            w: 600,
            h: 350,
        };
        layout.effects.radius = 28;
        layout.effects.border = 25;
        layout.opacity = 60;
    }
    for canvas in CANVASES {
        let mut c = Compositor::prepare(&scene, canvas, true).unwrap();
        let [w, h] = c.size();
        let mut out = vec![0; w * h * 4];
        let mut clean = out.clone();
        let mut ctrl = out.clone();
        c.set_layer_fade(2, Fade::default().retarget(0, 0, 1000));
        c.set_layer_fade(3, Fade::default().retarget(0, 0, 1000));
        for (time, strength) in [
            (0, 100),
            (12000, 75),
            (24000, 50),
            (48000, 0),
            (96000, 0),
            (0, 100),
        ] {
            let mut expected = scene.clone();
            expected.layers[1].layout_mut(canvas).opacity = strength;
            expected.layers[2].layout_mut(canvas).opacity = strength / 5 * 3;
            c.render(time, &mut out);
            c.clean_frame(&mut clean);
            Compositor::prepare(&expected, canvas, true)
                .unwrap()
                .render(time, &mut ctrl);
            assert!(out == ctrl, "{time} {canvas:?}");
            expected.layers.pop();
            Compositor::prepare(&expected, canvas, true)
                .unwrap()
                .render(time, &mut ctrl);
            assert!(clean == ctrl, "clean {time} {canvas:?}");
        }
    }
}

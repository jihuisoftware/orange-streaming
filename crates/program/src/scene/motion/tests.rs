use super::*;
use crate::scene::{
    Compositor, ImageStore, Input, Scene,
    capture::Frames,
    media::{Clip, Format, MediaFile},
};
use std::sync::Arc;

const INSET: Rect = Rect {
    x: 800,
    y: 600,
    w: 200,
    h: 400,
};

fn demo() -> Scene {
    let mut scene = Scene::new(1, "Keyframes".into());
    scene.background = [0; 3];
    scene.add(Input::Solid { rgb: [240; 3] }).unwrap();
    scene.layers[0].motion.landscape = Some(Box::new(Track {
        start_opacity: 100,
        repeat: Repeat::Once,
        keys: vec![Key {
            at_ms: 1000,
            bounds: INSET,
            opacity: 50,
            interpolation: Interpolation::Linear,
        }],
    }));
    scene
}

#[test]
fn motion_uses_exact_boundaries_and_preserves_valid_geometry_at_every_sample() {
    let mut scene = demo();
    let t = scene.layers[0].motion.landscape.as_mut().unwrap();
    let mid = Rect {
        x: 400,
        y: 300,
        w: 600,
        h: 700,
    };
    assert_eq!(t.at(Rect::FULL, Clock::Running(24_000)), (mid, 7500));
    for sample in 0..48_000 {
        let (r, alpha) = t.at(Rect::FULL, Clock::Running(sample));
        assert!(
            r.valid() && r.x + r.w == 1000 && r.y + r.h == 1000 && (5000..=10_000).contains(&alpha)
        );
    }
    assert_eq!(t.at(Rect::FULL, Clock::Running(u64::MAX)), (INSET, 5000));
    t.repeat = Repeat::Loop;
    assert_eq!(
        t.at(Rect::FULL, Clock::Running(48_000)),
        (Rect::FULL, 10_000)
    );
    assert_eq!(t.at(Rect::FULL, Clock::Inspect(48_000)), (INSET, 5000));
    t.repeat = Repeat::PingPong;
    assert_eq!(t.at(Rect::FULL, Clock::Running(48_000)), (INSET, 5000));
    assert_eq!(t.at(Rect::FULL, Clock::Running(72_000)), (mid, 7500));
    assert_eq!(
        t.at(Rect::FULL, Clock::Running(96_000)),
        (Rect::FULL, 10_000)
    );
    assert_eq!(
        t.at(Rect::FULL, Clock::Running(u64::MAX)),
        t.at(Rect::FULL, Clock::Running(u64::MAX % 96_000))
    );
    t.keys[0].interpolation = Interpolation::Hold;
    assert_eq!(
        t.at(Rect::FULL, Clock::Running(47_999)),
        (Rect::FULL, 10_000)
    );
    t.keys[0].interpolation = Interpolation::Smooth;
    assert_eq!(t.at(Rect::FULL, Clock::Running(12_000)).0.x, 125);
    t.keys.push(Key {
        at_ms: 1400,
        bounds: Rect::FULL,
        opacity: 0,
        interpolation: Interpolation::Linear,
    });
    assert_eq!(t.at(Rect::FULL, Clock::Running(57_600)), (mid, 2500));
}

#[test]
fn tracks_are_optional_and_reject_bad_times_rectangles_opacity_and_audio_only_layers() {
    let mut scene = demo();
    let layer = &mut scene.layers[0];
    let tracks = std::mem::take(&mut layer.motion);
    let json = serde_json::to_string(&scene).unwrap();
    assert!(!json.contains("motion"));
    assert_eq!(serde_json::from_str::<Scene>(&json).unwrap(), scene);
    scene.layers[0].motion = tracks;
    assert!(scene.validate().is_ok());
    let mut invalid = scene.clone();
    invalid.layers[0].input = Input::Media {
        clip: Clip::new(MediaFile {
            digest: "a".repeat(64),
            format: Format::Mp3,
        }),
    };
    assert!(invalid.validate().is_err());
    for n in 0..9 {
        let mut bad = scene.clone();
        let t = bad.layers[0].motion.landscape.as_mut().unwrap();
        let k = t.keys[0];
        match n {
            0 => t.start_opacity = 101,
            1 => t.keys[0].opacity = 101,
            2 => t.keys[0].bounds.w = 201,
            3 => t.keys[0].at_ms = 39,
            4 => t.keys.push(k),
            5 => t.keys[0].at_ms = MAX_MS + 1,
            6 => t.keys.clear(),
            7 => t.keys.push(Key { at_ms: 1039, ..k }),
            _ => t.keys = (1..=17).map(|i| Key { at_ms: 40 * i, ..k }).collect(),
        }
        assert!(bad.validate().is_err(), "case {n}");
    }
}

#[test]
fn every_layer_and_canvas_can_travel_with_a_full_track() {
    let dir = tempfile::tempdir().unwrap();
    let store = ImageStore::new(dir.path());
    let path = dir.path().join("dense.orange-scene");
    let mut scene = demo();
    for _ in 1..crate::scene::MAX_LAYERS {
        scene.add(Input::Solid { rgb: [50; 3] }).unwrap();
    }
    for layer in &mut scene.layers {
        let t = Track {
            start_opacity: 100,
            repeat: Repeat::Loop,
            keys: (1..=MAX_KEYS)
                .map(|i| Key {
                    at_ms: i as u32 * 30_000,
                    bounds: INSET,
                    opacity: 100,
                    interpolation: Interpolation::Smooth,
                })
                .collect(),
        };
        layer.motion.landscape = Some(Box::new(t.clone()));
        layer.motion.portrait = Some(Box::new(t));
    }
    let len = serde_json::to_vec(&scene).unwrap().len();
    assert!((32768..61440).contains(&len));
    store.export_scene(&scene, &path).unwrap();
    assert_eq!(store.import_scene(&path).unwrap(), scene);
}

#[test]
fn moving_cached_pictures_clear_old_rows_and_combine_three_opacities() {
    let mut scene = demo();
    let l = &mut scene.layers[0];
    l.landscape.opacity = 50;
    l.input = Input::Media {
        clip: Clip::new(MediaFile {
            format: Format::Mp4,
            digest: "a".repeat(64),
        }),
    };
    if let Input::Media { clip } = &mut l.input {
        clip.stretch = true;
    }
    let frames = Frames::from([(
        1,
        Arc::new(image::RgbaImage::from_pixel(
            1,
            1,
            image::Rgba([240, 240, 240, 255]),
        )),
    )]);
    let mut mixer = Compositor::prepare(&scene, Canvas::Landscape, true).unwrap();
    let mut out = vec![0; 320 * 180 * 4];
    let pixel = |pixels: &[u8], x: usize, y: usize| pixels[4 * (y * 320 + x)];
    for (t, alpha, x, y) in [
        (0, 60, 0, 0),
        (48_000, 30, 256, 108),
        (24_000, 45, 128, 54),
        (0, 60, 0, 0),
    ] {
        mixer.render_scene(100_000, Clock::Inspect(t), &mut out, &frames, |_| {
            (Some(0), 5000)
        });
        assert_eq!(pixel(&out, x, y), alpha);
        if x > 0 {
            assert_eq!(pixel(&out, x - 1, y), 0);
        }
        if y > 0 {
            assert_eq!(pixel(&out, x, y - 1), 0);
        }
    }
    mixer.render(0, &mut out);
    assert!(out.as_chunks::<4>().0.iter().all(|p| *p == [0, 0, 0, 255]));
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn orange_dawn_has_two_animated_layouts_and_no_external_dependencies() {
    let tmp = tempfile::tempdir().unwrap();
    let store = ImageStore::new(tmp.path());
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/templates/OrangeDawn.orange-scene"
    ));
    let scene = store.import_scene_from(&bytes[..]).unwrap();
    assert!(
        !scene.tone
            && scene.host().is_none()
            && scene.media_files().is_empty()
            && scene.bindings().is_empty()
    );
    assert!(
        scene
            .layers
            .iter()
            .all(|l| matches!(l.input, Input::Text { .. } | Input::Solid { .. }))
    );
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        let mut c = Compositor::prepare(&scene, canvas, false).unwrap();
        let [w, h] = c.size();
        let mut pixels = vec![0; w * h * 4];
        c.render(0, &mut pixels);
        let initial = pixels.clone();
        c.render(2400 * 48, &mut pixels);
        assert!(pixels.iter().zip(&initial).filter(|(a, b)| a != b).count() > w * h / 5);
        if let Some(dir) = std::env::var_os("ORANGE_TEST_MOTION_PREVIEWS") {
            let name = if canvas == Canvas::Landscape {
                "landscape.png"
            } else {
                "portrait.png"
            };
            let path = std::path::PathBuf::from(dir).join(name);
            assert!(!path.exists());
            image::save_buffer(path, &pixels, w as u32, h as u32, image::ColorType::Rgba8).unwrap();
        }
        c.render(0, &mut pixels);
        assert_eq!(pixels, initial);
    }
}

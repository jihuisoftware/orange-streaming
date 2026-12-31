use super::*;
use crate::{
    canvas::Canvas,
    scene::{
        Compositor, ImageStore, Input, Rect, Scene,
        capture::{Frames, Kind},
        effects::{Effects, Key, Rotation},
        live_layers::Fade,
    },
};
use image::{Rgba, RgbaImage};
use std::sync::Arc;

fn hard() -> Shadow {
    Shadow {
        x: 200,
        y: 200,
        opacity: 100,
        softness: 0,
        rgb: [0; 3],
    }
}
fn demo(input: Input, shadow: Shadow) -> Scene {
    let mut scene = Scene::new(1, "demo".into());
    scene.background = [200; 3];
    scene.add(input).unwrap();
    let layout = &mut scene.layers[0].landscape;
    layout.bounds = Rect {
        x: 250,
        y: 250,
        w: 500,
        h: 500,
    };
    layout.effects.shadow = Some(shadow);
    scene
}
fn pixel(buf: &[u8], x: usize, y: usize) -> [u8; 4] {
    buf.as_chunks::<4>().0[y * 320 + x]
}

#[test]
fn blur_is_symmetric_with_transparent_exterior_and_rounded_means() {
    let mut work = Scratch::default();
    for radius in [1, 2, 3, 13, 81] {
        let w = radius * 2 + 11;
        let h = radius * 2 + 3;
        let field = (0..w * h)
            .map(|i| ((i * 131 + 17) % 256) as u8)
            .collect::<Vec<_>>();
        let mut mask = field.clone();
        work.blur(&mut mask, w, radius);
        let reference = |from: &[u8], dx: usize, dy: usize| {
            let mut result = vec![0u8; from.len()];
            for y in 0..h {
                for x in 0..w {
                    let mut sum = 0;
                    for j in 0..=radius * 2 {
                        let i = x + j * dx;
                        let k = y + j * dy;
                        if i >= radius * dx
                            && i < w + radius * dx
                            && k >= radius * dy
                            && k < h + radius * dy
                        {
                            sum += usize::from(from[(k - radius * dy) * w + i - radius * dx]);
                        }
                    }
                    result[y * w + x] = ((sum + radius) / (radius * 2 + 1)) as u8;
                }
            }
            result
        };
        assert_eq!(mask, reference(&reference(&field, 1, 0), 0, 1));
    }
}

#[test]
fn presenter_shadow_uses_straight_alpha_and_disappears_on_frame_loss() {
    let mut scene = demo(
        Input::Avatar {
            digest: "a".repeat(64),
        },
        hard(),
    );
    scene.add(Input::Solid { rgb: [23, 45, 67] }).unwrap();
    scene.layers[1].landscape.bounds = Rect {
        x: 650,
        y: 770,
        w: 60,
        h: 60,
    };
    let mut c = Compositor::prepare(&scene, Canvas::Landscape, true).unwrap();
    let mut out = vec![0; 320 * 180 * 4];
    let mut frames = Frames::new();
    for reverse in [false, true] {
        let img = Arc::new(RgbaImage::from_fn(16, 9, |x, _| {
            let i = if reverse { 15 - x } else { x };
            let a = if i < 5 {
                0
            } else if i < 10 {
                128
            } else {
                255
            };
            Rgba([213, 38, 118, a])
        }));
        scene.place_host(&mut frames, img.clone());
        let original = img.as_raw().clone();
        c.render_frames(0, &mut out, &frames);
        assert_eq!(pixel(&out, 110, 144)[0], if reverse { 0 } else { 200 });
        assert_eq!(pixel(&out, 162, 144), [100, 100, 100, 255]);
        assert_eq!(pixel(&out, 233, 144)[0], if reverse { 200 } else { 0 });
        assert_eq!(pixel(&out, 218, 144), [23, 45, 67, 255]);
        assert_eq!(img.as_raw(), &original);
    }
    c.render_frames(1920, &mut out, &Frames::new());
    assert_eq!(pixel(&out, 110, 144), [200, 200, 200, 255]);
    assert_eq!(pixel(&out, 162, 144), [200, 200, 200, 255]);
    let mut portrait = Compositor::prepare(&scene, Canvas::Portrait, true).unwrap();
    portrait.render_frames(1920, &mut out, &Frames::new());
    assert!(portrait.layers.iter().all(|l| l.shadow.is_none()));
}

#[test]
fn masked_alpha_never_shapes_a_shadow_and_missing_capture_stays_neutral() {
    let mut scene = demo(
        Input::Capture {
            source: Kind::Window,
            target: None,
            stretch: true,
            standby_on_loss: false,
        },
        hard(),
    );
    scene.layers[0].masks.push(Rect {
        x: 0,
        y: 0,
        w: 250,
        h: 1000,
    });
    let fx = &mut scene.layers[0].landscape.effects;
    fx.key = Some(Key::default());
    fx.mirror = true;
    let mut c = Compositor::prepare(&scene, Canvas::Landscape, true).unwrap();
    let mut out = vec![0; 320 * 180 * 4];
    let mut original = vec![];
    for private in [[230, 60, 18, 255], [255, 255, 0, 0], [0, 255, 0, 255]] {
        let image = RgbaImage::from_fn(40, 20, |x, _| {
            Rgba(if x < 10 { private } else { [0, 255, 0, 255] })
        });
        c.render_frames(0, &mut out, &Frames::from([(1, Arc::new(image))]));
        assert_eq!(pixel(&out, 125, 144), [200, 200, 200, 255]);
        assert_eq!(pixel(&out, 242, 144), [0, 0, 0, 255]);
        if original.is_empty() {
            original = out.clone();
        } else {
            assert_eq!(out, original);
        }
    }
    c.render(0, &mut out);
    assert_eq!(pixel(&out, 171, 70), [45, 52, 63, 255]);
    assert_eq!(pixel(&out, 242, 144), [200, 200, 200, 255]);
}

#[test]
fn fade_repaints_the_entire_halo_without_touching_the_clean_view() {
    let mut scene = demo(
        Input::Solid { rgb: [250, 80, 30] },
        Shadow {
            softness: 100,
            ..hard()
        },
    );
    scene.layers[0].overlay = true;
    let mut c = Compositor::prepare(&scene, Canvas::Landscape, true).unwrap();
    let mut out = vec![0; 320 * 180 * 4];
    let mut clean = out.clone();
    c.set_layer_fade(1, Fade::default().retarget(0, 0, 1000));
    let mut previous = None;
    for (at, want) in [(0, 0), (24000, 100), (48000, 200)] {
        c.render(at, &mut out);
        assert_eq!(pixel(&out, 150, 139)[0], want);
        let edge = pixel(&out, 150, 154)[0];
        if let Some(value) = previous {
            assert!(edge > value);
        }
        previous = Some(edge);
        if at == 0 {
            assert!(edge > 0 && edge < 200);
        }
        c.clean_frame(&mut clean);
        assert!(
            clean
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [200, 200, 200, 255])
        );
        let copy = out.clone();
        c.render(at, &mut out);
        assert_eq!(copy, out);
    }
    assert_eq!(out, clean);
}

#[test]
fn signed_offsets_clip_at_the_canvas_and_settings_survive_exchange() {
    let mut scene = demo(
        Input::Solid { rgb: [47, 91, 151] },
        Shadow {
            x: -250,
            y: -250,
            rgb: [117, 29, 13],
            ..hard()
        },
    );
    scene.layers[0].landscape.bounds = Rect {
        x: 10,
        y: 10,
        w: 500,
        h: 500,
    };
    scene.layers[0].landscape.effects.rotation = Rotation::Half;
    let mut c = Compositor::prepare(&scene, Canvas::Landscape, true).unwrap();
    let mut out = vec![0; 320 * 180 * 4];
    c.render(0, &mut out);
    assert_eq!(pixel(&out, 0, 0), [117, 29, 13, 255]);
    assert_eq!(pixel(&out, 319, 179), [200, 200, 200, 255]);
    let root = tempfile::tempdir().unwrap();
    let store = ImageStore::new(root.path());
    let path = root.path().join("shadow.orange-scene");
    store.export_scene(&scene, &path).unwrap();
    assert_eq!(store.import_scene(&path).unwrap(), scene);
    let old = Effects {
        border: 12,
        ..Default::default()
    };
    let wire = serde_json::to_string(&old).unwrap();
    assert!(!wire.contains("shadow"));
    assert_eq!(serde_json::from_str::<Effects>(&wire).unwrap(), old);
    for invalid in [
        Shadow { x: 251, ..hard() },
        Shadow { y: -251, ..hard() },
        Shadow {
            softness: 151,
            ..hard()
        },
        Shadow {
            opacity: 101,
            ..hard()
        },
        Shadow {
            opacity: 0,
            ..hard()
        },
    ] {
        scene.layers[0].landscape.effects.shadow = Some(invalid);
        assert!(scene.validate().is_err());
    }
}

#[test]
fn soft_shadow_respects_rounded_corners_and_border_alpha() {
    let mut scene = demo(Input::Solid { rgb: [0, 255, 0] }, hard());
    let fx = &mut scene.layers[0].landscape.effects;
    fx.key = Some(Key::default());
    fx.radius = 25;
    fx.border = 65;
    let mut mixer = Compositor::prepare(&scene, Canvas::Landscape, true).unwrap();
    let mut pixels = vec![0; 320 * 180 * 4];
    mixer.render(0, &mut pixels);
    // Foreground occupies [80,240) x [45,135), shadow starts at (98,63).
    // The green key removes the fill but leaves the opaque rounded border.
    assert_eq!(pixel(&pixels, 161, 150), [0, 0, 0, 255]);
    assert_eq!(pixel(&pixels, 161, 140), [200, 200, 200, 255]);
    assert_eq!(pixel(&pixels, 256, 151), [200, 200, 200, 255]);
    assert_eq!(pixel(&pixels, 255, 102), [0, 0, 0, 255]);
}

#[test]
#[ignore = "synthetic 720p25 dual-canvas CPU measurement, run without competing builds"]
fn changing_presenter_shadow_cost() {
    use std::time::Instant;
    let mut scene = demo(
        Input::Avatar {
            digest: "a".repeat(64),
        },
        Shadow::default(),
    );
    scene.layers[0].portrait = scene.layers[0].landscape;
    let frames: Vec<_> = (0..3)
        .map(|j| {
            let mut frames = Frames::new();
            scene.place_host(
                &mut frames,
                Arc::new(RgbaImage::from_fn(512, 512, |x, y| {
                    let dx = x as i32 - 248 - 8 * j;
                    let dy = y as i32 - 256;
                    Rgba([
                        238,
                        142,
                        46,
                        if dx * dx + dy * dy < 240 * 240 {
                            255
                        } else {
                            0
                        },
                    ])
                })),
            );
            frames
        })
        .collect();
    let mut output = vec![0; 1280 * 720 * 4];
    let mut times = vec![];
    let mut mixers = [Canvas::Landscape, Canvas::Portrait]
        .map(|canvas| Compositor::prepare(&scene, canvas, false).unwrap());
    for i in 0..105 {
        let now = Instant::now();
        for mixer in &mut mixers {
            mixer.render_frames(i * 1920, &mut output, &frames[i as usize % 3]);
            std::hint::black_box(&output);
        }
        if i >= 5 {
            times.push(now.elapsed().as_micros());
        }
    }
    times.sort_unstable();
    println!(
        "Shadow timing evidence {}",
        serde_json::json!({"pairs":times.len(),"p50_us":times[49],"p95_us":times[94],"max_us":times[99],"over_40ms":times.iter().filter(|n|**n>40000).count()})
    );
}

#[test]
#[cfg(any(windows, target_os = "macos"))]
fn moonlight_is_self_contained_and_rewinds_without_shadow_trails() {
    let temp = tempfile::tempdir().unwrap();
    let store = ImageStore::new(temp.path());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/templates/Moonlight.orange-scene");
    let scene = store.import_scene(&path).unwrap();
    assert!(scene.bindings().is_empty() && !scene.tone);
    assert_eq!(scene.layers.len(), 12);
    assert!(
        scene
            .layers
            .iter()
            .all(|l| matches!(l.input, Input::Solid { .. } | Input::Text { .. }))
    );
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        let mut c = Compositor::prepare(&scene, canvas, false).unwrap();
        let [w, h] = c.size();
        let mut pixels = vec![0; w * h * 4];
        c.render(0, &mut pixels);
        let first = pixels.clone();
        c.render(48 * 2800, &mut pixels);
        assert!(first.iter().zip(&pixels).filter(|(a, b)| a != b).count() > w * h / 40);
        let rendered = pixels.clone();
        c.render(0, &mut pixels);
        assert!(first == pixels);
        let mut plain = scene.clone();
        for layer in &mut plain.layers {
            layer.layout_mut(canvas).effects.shadow = None;
        }
        let mut other = Compositor::prepare(&plain, canvas, false).unwrap();
        other.render(48 * 2800, &mut pixels);
        assert!(pixels.iter().zip(&rendered).filter(|(a, b)| a != b).count() > w * h / 40);
        if let Some(dir) = std::env::var_os("ORANGE_TEST_SHADOW_PREVIEWS") {
            let out = std::path::PathBuf::from(dir).join(format!("{}.png", canvas.key()));
            assert!(!out.exists());
            image::save_buffer(out, &rendered, w as u32, h as u32, image::ColorType::Rgba8)
                .unwrap();
        }
    }
}

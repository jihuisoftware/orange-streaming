use super::*;
use crate::{
    canvas::Canvas,
    scene::{
        ImageStore, Input, Rect, Scene,
        capture::{Frames, Kind},
        effects::{Key, Rotation},
    },
};
use image::{Rgba, RgbaImage};
use std::sync::Arc;

fn source() -> Scene {
    let mut s = Scene::new(1, "Balance".into());
    s.add(Input::Capture {
        source: Kind::Camera,
        standby_on_loss: false,
        target: None,
        stretch: true,
    })
    .unwrap();
    s
}
fn render(s: &Scene, canvas: Canvas, frames: &Frames) -> (Compositor, Vec<u8>) {
    let mut mixer = Compositor::prepare(s, canvas, true).unwrap();
    let [w, h] = mixer.size();
    let mut out = vec![0; w * h * 4];
    mixer.render_frames(0, &mut out, frames);
    (mixer, out)
}
fn uniform(pixel: [u8; 4]) -> Frames {
    Frames::from([(1, Arc::new(RgbaImage::from_pixel(80, 60, Rgba(pixel))))])
}

#[test]
fn white_balance_uses_the_original_patch_once_and_keeps_layouts_independent() {
    let mut s = source();
    let original = [95, 135, 154, 255];
    let frames = uniform(original);
    let mut fx = s.layers[0].landscape.effects;
    fx.balance = Balance {
        warmth: -40,
        tint: 25,
        gamma: 130,
    };
    s.layers[0].landscape.effects = fx;
    let (first, p) = render(&s, Canvas::Landscape, &frames);
    let chosen = first.neutral_balance(1, [160, 90], &p).unwrap();
    assert!(chosen.warmth > 0 && chosen.tint > 0);
    assert_eq!(chosen.gamma, 130);
    s.layers[0].landscape.effects.balance = chosen;
    let (second, p) = render(&s, Canvas::Landscape, &frames);
    assert_eq!(second.neutral_balance(1, [160, 90], &p), Ok(chosen));
    let [r, g, b, a] = p.as_chunks::<4>().0[0];
    assert!(r > 135 && r.abs_diff(g) <= 2 && g.abs_diff(b) <= 2);
    assert_eq!(a, 255);
    assert_eq!(render(&s, Canvas::Portrait, &frames).1[..4], original);
    assert_eq!(frames[&1].get_pixel(0, 0).0, original);
}

#[test]
fn white_balance_rejects_obscured_or_unreliable_references() {
    let mut s = source();
    let frames = uniform([94, 108, 120, 255]);
    let rejected = |s: &Scene, f: &Frames| {
        let (m, p) = render(s, Canvas::Landscape, f);
        assert!(m.neutral_balance(1, [160, 90], &p).is_err());
    };
    rejected(&s, &Frames::default());
    for pixel in [
        [0, 0, 0, 255],
        [255; 4],
        [24, 105, 199, 255],
        [130, 120, 140, 205],
    ] {
        rejected(&s, &uniform(pixel));
    }
    let mut patch = frames.clone();
    Arc::make_mut(patch.get_mut(&1).unwrap()).put_pixel(40, 30, Rgba([105, 185, 130, 255]));
    rejected(&s, &patch);
    let (m, mut p) = render(&s, Canvas::Landscape, &frames);
    assert!(m.neutral_balance(1, [0, 90], &p).is_err());
    assert!(m.neutral_balance(1, [usize::MAX, 90], &p).is_err());
    p[(90 * 320 + 160) * 4] = 218;
    assert!(m.neutral_balance(1, [160, 90], &p).is_err());
    s.layers[0].landscape.opacity = 90;
    rejected(&s, &frames);
    s.layers[0].landscape.opacity = 100;
    s.layers[0].landscape.effects.key = Some(Key::default());
    rejected(&s, &uniform([0, 255, 0, 255]));
    s.add(Input::Solid {
        rgb: [94, 108, 120],
    })
    .unwrap();
    rejected(&s, &frames);
}

#[test]
fn white_balance_respects_rotated_masks_keying_and_alpha_before_colour() {
    let mut s = source();
    s.layers[0].masks.push(Rect {
        x: 0,
        y: 0,
        w: 250,
        h: 1000,
    });
    let fx = &mut s.layers[0].landscape.effects;
    fx.rotation = Rotation::Right;
    fx.balance = Balance {
        warmth: 90,
        tint: 60,
        gamma: 170,
    };
    fx.key = Some(Key::default());
    fx.brightness = 15;
    let frames = Frames::from([(
        1,
        Arc::new(RgbaImage::from_fn(100, 50, |x, _| {
            Rgba(match x {
                0..25 => [92, 114, 140, 255],
                25..50 => [0, 255, 0, 255],
                50..75 => [92, 114, 140, 0],
                _ => [92, 114, 140, 255],
            })
        })),
    )]);
    let (m, p) = render(&s, Canvas::Landscape, &frames);
    let pixel = |y: usize| p.as_chunks::<4>().0[y * 320 + 160];
    assert_eq!(pixel(21), [0, 0, 0, 255]);
    for y in [67, 112] {
        assert_eq!(&pixel(y)[..3], &s.background);
    }
    for y in [21, 67, 112] {
        assert!(m.neutral_balance(1, [160, y], &p).is_err());
    }
    assert!(m.neutral_balance(1, [160, 158], &p).is_ok());
}

#[test]
fn white_balance_default_omitted_and_invalid_packages_refused() {
    let mut s = source();
    s.layers[0].landscape.effects.flip = true;
    let original = serde_json::to_string(&s).unwrap();
    assert!(!original.contains("balance"));
    assert_eq!(
        serde_json::to_string(&serde_json::from_str::<Scene>(&original).unwrap()).unwrap(),
        original
    );
    for (warmth, tint, gamma) in [(101, 0, 100), (0, -101, 100), (0, 0, 49), (0, 0, 201)] {
        s.layers[0].portrait.effects.balance = Balance {
            warmth,
            tint,
            gamma,
        };
        assert!(s.validate().is_err());
    }
    s.layers[0].portrait.effects.balance = Balance {
        warmth: 100,
        tint: -100,
        gamma: 200,
    };
    let dir = tempfile::tempdir().unwrap();
    let store = ImageStore::new(dir.path());
    let path = dir.path().join("balance.orange-scene");
    store.export_scene(&s, &path).unwrap();
    assert_eq!(store.import_scene(&path).unwrap(), s);
    let page = dir.path().join("balance.orange-layout");
    use crate::scene::blueprint::Blueprint;
    Blueprint::from_scenes(std::slice::from_ref(&s))
        .unwrap()
        .save(&page)
        .unwrap();
    let template = Blueprint::open(&page).unwrap();
    let recreated = template.pages()[0]
        .instantiate("New scene".into(), &[])
        .unwrap();
    assert_eq!(recreated.layers[0].landscape, s.layers[0].landscape);
    assert_eq!(recreated.layers[0].portrait, s.layers[0].portrait);
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn white_balance_practice_scene_matches_both_canvases() {
    let temp = tempfile::tempdir().unwrap();
    let store = ImageStore::new(temp.path());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/templates/GrayCard.orange-scene");
    let original = store.import_scene(&path).unwrap();
    assert!(original.bindings().is_empty() && !original.tone);
    assert!(
        original
            .layers
            .iter()
            .all(|l| matches!(l.input, Input::Solid { .. } | Input::Text { .. }))
    );
    for (canvas, source, reference) in [
        (Canvas::Landscape, [28, 58], [72, 58]),
        (Canvas::Portrait, [50, 36], [50, 71]),
    ] {
        let mut scene = original.clone();
        let mut mixer = Compositor::prepare(&scene, canvas, false).unwrap();
        let [w, h] = mixer.size();
        let mut pixels = vec![0; 4 * w * h];
        mixer.render(0, &mut pixels);
        let point = |[a, b]: [usize; 2]| [a * w / 100, b * h / 100];
        let swatch = |data: &[u8], pos| {
            let [x, y] = point(pos);
            data.as_chunks::<4>().0[y * w + x]
        };
        assert_eq!(swatch(&pixels, source), [95, 135, 154, 255]);
        let expected = swatch(&pixels, reference);
        assert!(expected[..3].iter().all(|v| v.abs_diff(128) <= 2));
        if let Some(folder) = std::env::var_os("ORANGE_GRAY_CARD_PREVIEWS") {
            let output =
                std::path::PathBuf::from(folder).join(format!("gray-card-{}.png", canvas.key()));
            assert!(!output.exists());
            image::save_buffer(output, &pixels, w as u32, h as u32, image::ColorType::Rgba8)
                .unwrap();
        }
        let edit = mixer.neutral_balance(12, point(source), &pixels).unwrap();
        assert_eq!(edit, scene.layers[6].layout(canvas).effects.balance);
        scene.layers[11].layout_mut(canvas).effects.balance = edit;
        Compositor::prepare(&scene, canvas, false)
            .unwrap()
            .render(0, &mut pixels);
        assert_eq!(swatch(&pixels, source), expected);
    }
}

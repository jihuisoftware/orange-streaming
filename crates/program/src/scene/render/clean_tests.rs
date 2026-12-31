use super::*;
use crate::scene::{
    ImageStore, Rect,
    blueprint::Blueprint,
    motion::{Interpolation, Key, Repeat},
};

#[test]
fn clean_view_matches_an_independent_composition_without_touching_the_programme_cache() {
    let mut scene = Scene::new(1, "Demo".into());
    scene.add(Input::Pattern).unwrap();
    scene.add(Input::Solid { rgb: [239, 80, 33] }).unwrap();
    scene.add(Input::Solid { rgb: [21, 176, 76] }).unwrap();
    scene
        .add(Input::Solid {
            rgb: [230, 199, 17],
        })
        .unwrap();
    scene.layers[1].overlay = true;
    scene.layers[3].overlay = true;
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        let l = scene.layers[1].layout_mut(canvas);
        l.bounds = Rect {
            x: 10,
            y: 150,
            w: 520,
            h: 510,
        };
        l.opacity = 72;
        l.effects.shadow = Some(super::super::effects::Shadow {
            x: -137,
            y: 193,
            softness: 123,
            ..Default::default()
        });
        l.effects.radius = 28;
        l.effects.border = 47;
        *scene.layers[1].motion.slot(canvas) = Some(Box::new(Track {
            repeat: Repeat::PingPong,
            start_opacity: 100,
            keys: vec![Key {
                at_ms: 1000,
                bounds: Rect {
                    x: 640,
                    y: 480,
                    w: 320,
                    h: 410,
                },
                opacity: 45,
                interpolation: Interpolation::Smooth,
            }],
        }));
        let top = scene.layers[2].layout_mut(canvas);
        top.bounds = Rect {
            x: 220,
            y: 200,
            w: 660,
            h: 560,
        };
        top.opacity = 53;
        top.effects.shadow = Some(Default::default());
        scene.layers[3].layout_mut(canvas).bounds = Rect {
            x: 920,
            y: 10,
            w: 60,
            h: 130,
        };
    }
    let mut expected = scene.clone();
    expected.layers.retain(|l| !l.overlay);
    let mut ordinary = scene.clone();
    for l in &mut ordinary.layers {
        l.overlay = false;
    }
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        let mut both = Compositor::prepare(&scene, canvas, true).unwrap();
        let mut reference = Compositor::prepare(&expected, canvas, true).unwrap();
        let mut original = Compositor::prepare(&ordinary, canvas, true).unwrap();
        let mut stream = both.cache.clone();
        let mut clean = stream.clone();
        let mut control = stream.clone();
        for sample in [0, 1920, 19400, 48000, 48000, 91200, 0] {
            both.render(sample, &mut stream);
            both.clean_frame(&mut clean);
            reference.render(sample, &mut control);
            assert!(
                clean == control && clean != stream,
                "clean {canvas:?} at {sample}"
            );
            original.render(sample, &mut control);
            assert!(
                stream == control && both.cache == control,
                "programme cache"
            );
            both.clean_frame(&mut clean);
            assert!(clean == reference.cache);
        }
    }
}

#[test]
fn clean_view_keeps_inherited_masks_and_preserves_the_flag_in_bundles_and_layouts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("image.png");
    image::RgbaImage::from_pixel(48, 48, image::Rgba([226, 10, 17, 255]))
        .save(&path)
        .unwrap();
    let store = ImageStore::new(dir.path());
    let digest = store.import_file(&path).unwrap();
    let mut scene = Scene::new(1, "Demo".into());
    for _ in 0..2 {
        scene
            .add(Input::Image {
                digest: digest.clone(),
                stretch: true,
            })
            .unwrap();
    }
    assert!(!serde_json::to_string(&scene).unwrap().contains("overlay"));
    let owner = &mut scene.layers[1];
    owner.overlay = true;
    owner.masks.push(Rect {
        x: 0,
        y: 0,
        w: 500,
        h: 1000,
    });
    owner.landscape.bounds = Rect {
        x: 100,
        y: 80,
        w: 300,
        h: 150,
    };
    scene.add(Input::Solid { rgb: [222, 119, 0] }).unwrap();
    scene.layers[2].overlay = true;
    let bundle = dir.path().join("test.orange-scene");
    store.export_scene(&scene, &bundle).unwrap();
    let restored = store.import_scene(&bundle).unwrap();
    assert_eq!(restored, scene);
    let layout = Blueprint::from_scenes(&[scene]).unwrap();
    let replaced = layout.pages()[0]
        .instantiate(
            "New".into(),
            &[Some(crate::scene::blueprint::Binding::Image(digest))],
        )
        .unwrap();
    assert!(
        !replaced.layers[0].overlay && replaced.layers[1].overlay && replaced.layers[2].overlay
    );
    let pics = store.load(&replaced).unwrap();
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        let mut c = Compositor::with_pictures(&replaced, canvas, true, &pics).unwrap();
        let mut picture = c.cache.clone();
        c.render(0, &mut picture);
        assert_eq!(picture[..4], [222, 119, 0, 255]);
        c.clean_frame(&mut picture);
        assert_eq!(picture[..4], [0, 0, 0, 255]);
        assert_eq!(picture[c.width * 4 - 4..c.width * 4], [226, 10, 17, 255]);
    }
}

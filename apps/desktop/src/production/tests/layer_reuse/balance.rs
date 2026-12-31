//! Verify independent colour correction on both encoded layouts and the
//! private clean file. Samples are well inside the solid calibration bands.
use super::*;
use orange_program::scene::{
    Compositor,
    effects::{Balance, Key as Chroma},
};

fn measure(file: &Path, rate: Rate, _origin: u64, tall: bool, clean: bool) -> Value {
    let placement::Frames {
        size: [w, h],
        counts,
        gaps,
        rgb,
    } = placement::decode(file, rate, tall);
    let graded = if tall { [72u8, 135, 178] } else { [150u8; 3] };
    let background = [24, 34, 61];
    let mut max = 0;
    for (i, frame) in rgb.chunks_exact(w * h * 3).enumerate() {
        let at = |x: usize| frame.as_chunks::<3>().0[h / 2 * w + w * x / 100];
        for (x, expected) in [
            (6, background),
            (28, graded),
            (50, if clean { graded } else { [200, 30, 31] }),
            (73, [0; 3]),
            (94, background),
        ] {
            let actual = at(x);
            for k in 0..3 {
                let error = expected[k].abs_diff(actual[k]);
                assert!(
                    error <= 12,
                    "frame {i} x={x} expected {expected:?} actual {actual:?}"
                );
                max = max.max(error);
            }
        }
    }
    json!({"portrait":tall,"clean":clean,"frames":counts[0],"aac_packets":counts[1],
        "peak_rgb_error":max,"max_pts_error_us":gaps,"expected_rgb":graded})
}

fn run(rate: Rate) -> Value {
    let (dir, _, panel) = prepare(&format!("balance-{}", rate.fps()));
    let _cleanup = background::Cleanup;
    let store = ImageStore::new(&background::root());
    let file = dir.join("reference.png");
    image::RgbaImage::from_fn(128, 64, |x, _| {
        image::Rgba(match x {
            0..16 => [0, 255, 0, 255],
            16..112 => [95, 135, 154, 255],
            _ => [10, 170, 220, 0],
        })
    })
    .save(&file)
    .unwrap();
    let mut scene = Scene::new(1, "Reference".into());
    scene.background = [24, 34, 61];
    let id = scene
        .add(Input::Image {
            digest: store.import_file(&file).unwrap(),
            stretch: true,
        })
        .unwrap();
    let layer = &mut scene.layers[0];
    layer.masks.push(Rect {
        x: 650,
        y: 0,
        w: 160,
        h: 1000,
    });
    layer.landscape.effects.key = Some(Chroma::default());
    layer.landscape.effects.balance.gamma = 130;
    layer.portrait.effects.key = Some(Chroma::default());
    layer.portrait.effects.balance = Balance {
        warmth: -60,
        ..Default::default()
    };
    scene.add(Input::Solid { rgb: [200, 30, 31] }).unwrap();
    let overlay = &mut scene.layers[1];
    overlay.overlay = true;
    overlay.landscape.bounds = Rect {
        x: 400,
        y: 200,
        w: 200,
        h: 600,
    };
    overlay.portrait = overlay.landscape;
    let mut mixer = Compositor::with_pictures(
        &scene,
        Canvas::Landscape,
        true,
        &store.load(&scene).unwrap(),
    )
    .unwrap();
    let [w, h] = mixer.size();
    let mut pixels = vec![0; w * h * 4];
    mixer.render(0, &mut pixels);
    let balance = mixer.neutral_balance(id, [w / 4, h / 2], &pixels).unwrap();
    assert_eq!(
        balance,
        Balance {
            warmth: 68,
            tint: 24,
            gamma: 130
        }
    );
    scene.layers[0].landscape.effects.balance = balance;
    let mut report = verify_effect(scene, panel, dir, rate, measure);
    report["balance"] = json!(balance);
    report
}

#[test]
#[ignore = "matching packaged worker, two loopback receivers, clean MP4 and FFmpeg"]
fn white_balance_survives_scene_transfer_and_clean_output() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        println!("Balance outputs evidence {}", run(rate));
    }
}

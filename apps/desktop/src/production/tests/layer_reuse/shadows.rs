//! Independent receivers check the keyed silhouette, transparent pixels,
//! penumbra and layer fade against programme time. The clean recording
//! must not contain either the foreground or its shadow.
use super::*;
use orange_program::scene::{
    effects::{Key as Chroma, Shadow},
    motion::{Interpolation, Key, Repeat, Track},
};

fn measure(file: &Path, rate: Rate, origin: u64, tall: bool, clean: bool) -> Value {
    let placement::Frames {
        size: [w, h],
        counts,
        gaps,
        rgb,
    } = placement::decode(file, rate, tall);
    let mut max_error = 0.;
    let mut minimum = 255;
    let mut maximum = 0;
    let mut full = 0;
    let mut soft = 0;
    let mut clear = 0;
    for (i, frame) in rgb.chunks_exact(w * h * 3).enumerate() {
        let colour = |x, y| frame.as_chunks::<3>().0[y * w + x];
        if clean {
            assert!(
                frame.iter().all(|&v| v.abs_diff(200) < 9),
                "private frame {i}"
            );
            continue;
        }
        // Both layouts are 90 px on the short edge after scaling. The
        // authored offset is 200 per mille. Probe below the picture.
        let x = |n: usize| if tall { n - 18 } else { n + 18 };
        let y = h * 3 / 4 + 9;
        for at in [w * 5 / 16, w * 7 / 16] {
            assert!(
                colour(x(at), y).iter().all(|&c| c.abs_diff(200) < 10),
                "key or alpha leak on frame {i}"
            );
        }
        let centre = colour(x(w * 5 / 8), y)[0];
        let edge = colour(x(w * 5 / 8), h * 3 / 4 + 18)[0];
        let outside = colour(x(w * 5 / 8), h * 3 / 4 + 31)[0];
        minimum = minimum.min(centre);
        maximum = maximum.max(centre);
        let sample = origin + i as u64 * rate.samples() as u64;
        let strength = (sample % 153600).abs_diff(76800) as f64 / 76800.;
        let error = (f64::from(centre) - (200. - 160. * strength)).abs();
        assert!(
            error < 12.,
            "frame {i} expected strength {strength} actual {centre} at {sample}"
        );
        max_error = f64::max(max_error, error);
        assert!(outside.abs_diff(200) < 9);
        if strength > 0.94 {
            let [r, g, b] = colour(w * 5 / 8, h / 2);
            assert!(r > 175 && g < 70 && b < 90);
            assert!(
                centre < 60 && (88..=156).contains(&edge),
                "penumbra {centre} {edge} {outside}"
            );
            full += 1;
        } else if strength < 0.06 {
            assert!(centre >= 180);
            clear += 1;
        } else {
            soft += 1;
        }
    }
    if !clean {
        assert!(full > 1 && soft > 15 && clear > 1);
    }
    json!({"portrait":tall,"clean":clean,"frames":counts[0],"audio_packets":counts[1],
        "max_pts_error_us":gaps,"full":full,"partial":soft,"faded":clear,
        "shadow_range":(!clean).then_some([minimum,maximum]),"max_channel_error":max_error})
}

fn run(rate: Rate) -> Value {
    let (dir, _, mut panel) = prepare(&format!("layer-shadow-{}", rate.fps()));
    let _cleanup = background::Cleanup;
    let root = background::root();
    let store = ImageStore::new(&root);
    let file = dir.join("fixture.png");
    image::RgbaImage::from_fn(128, 64, |x, _| {
        image::Rgba(match x {
            0..32 => [0, 255, 0, 255],
            32..64 => [10, 90, 220, 0],
            _ => [214, 29, 55, 255],
        })
    })
    .save(&file)
    .unwrap();
    let mut scene = Scene::new(1, "Shadow".into());
    scene.background = [200; 3];
    scene
        .add(Input::Image {
            digest: store.import_file(&file).unwrap(),
            stretch: true,
        })
        .unwrap();
    let layer = &mut scene.layers[0];
    layer.overlay = true;
    let bounds = Rect {
        x: 250,
        y: 250,
        w: 500,
        h: 500,
    };
    for (canvas, x) in [(Canvas::Landscape, 200), (Canvas::Portrait, -200)] {
        let view = layer.layout_mut(canvas);
        view.bounds = bounds;
        view.effects.key = Some(Chroma::default());
        view.effects.radius = 12;
        view.effects.shadow = Some(Shadow {
            x,
            y: 200,
            softness: 100,
            opacity: 80,
            rgb: [0; 3],
        });
        *layer.motion.slot(canvas) = Some(Box::new(Track {
            repeat: Repeat::PingPong,
            start_opacity: 100,
            keys: vec![Key {
                at_ms: 1600,
                bounds,
                opacity: 0,
                interpolation: Interpolation::Linear,
            }],
        }));
    }
    let bundle = dir.join("shadow.orange-scene");
    store.export_scene(&scene, &bundle).unwrap();
    let mut deck = Deck::default();
    deck.scenes[0] = store.import_scene(&bundle).unwrap();
    assert_eq!(scene, deck.scenes[0]);
    let mut desk = PlacementDesk::with_deck(&root, deck);
    let deadline = Instant::now() + Duration::from_secs(10);
    while desk.editor.ready().is_none() {
        assert!(
            Instant::now() < deadline,
            "waiting for the imported image preview"
        );
        desk.draw(vec![]);
        thread::sleep(Duration::from_millis(15));
    }
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|p| p.local_addr().unwrap().to_string());
    drop(ports);
    panel.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    panel.profile.rate = rate;
    panel.open = true;
    let recording = panel.recording.as_mut().unwrap();
    recording.clean = true;
    recording.canvas = Some(Canvas::Landscape);
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut panel, &desk.editor);
    let state = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 5100
            && s["destinations"]
                .as_array()
                .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|d| d["state"] == "sending"))
    });
    assert_eq!(state["recording"]["clean"], true);
    for d in state["destinations"].as_array().unwrap() {
        assert_eq!(d["quality"]["retries"], 0);
        assert_eq!(d["quality"]["skipped_frames"], 0);
    }
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |i: usize| {
        state["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let measurements = [
        measure(&dir.join("wide.flv"), rate, origin(0), false, false),
        measure(&dir.join("tall.flv"), rate, origin(1), true, false),
        measure(&files[0], rate, 0, false, true),
    ];
    json!({"fps":rate.fps(),"outputs":measurements,"skips":0,"retries":0,"package_roundtrip":true})
}

#[test]
#[ignore = "two local RTMP receivers, clean recording, packaged worker and FFmpeg"]
fn keyed_shadow_follows_layer_fade_and_stays_out_of_clean_recording() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        println!("Shadow outputs evidence {}", run(rate));
    }
}

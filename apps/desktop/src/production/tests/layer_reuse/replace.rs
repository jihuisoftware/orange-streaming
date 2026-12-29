//! Apply a reviewed edit while the original image is live. Decode every output.
use super::*;
use orange_program::scene::slideshow::{Show, Slide};

fn fixture(dir: &Path, store: &ImageStore) -> (Deck, String, String) {
    let picture = |name: &str, color| {
        let mut pic = image::RgbaImage::from_pixel(160, 90, image::Rgba(color));
        for y in 40..50 {
            for x in 75..85 {
                pic.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
            }
        }
        let path = dir.join(name);
        pic.save(&path).unwrap();
        store.import_file(&path).unwrap()
    };
    let old = picture("original.png", [18, 202, 41, 255]);
    let new = picture("replacement.png", [13, 30, 219, 255]);
    let mut main = Scene::new(1, "Main".into());
    main.add(Input::Pattern).unwrap();
    main.tone = true;
    for _ in 0..2 {
        main.add(Input::Image {
            digest: old.clone(),
            stretch: true,
        })
        .unwrap();
    }
    main.layers[1].landscape.visible = false;
    main.layers[1].portrait.visible = false;
    main.layers[1].masks.push(COVER);
    let mut slides = Scene::new(2, "Loop".into());
    slides.add(Input::Pattern).unwrap();
    slides.tone = true;
    slides
        .add(Input::Slideshow {
            show: Show {
                slides: [600, 800]
                    .map(|duration_ms| Slide {
                        duration_ms,
                        digest: old.clone(),
                    })
                    .into(),
                stretch: true,
                ..Default::default()
            },
        })
        .unwrap();
    slides.layers[1].masks.push(COVER);
    let mut donor = Scene::new(3, "Donor".into());
    donor
        .add(Input::Image {
            digest: new.clone(),
            stretch: true,
        })
        .unwrap();
    donor.layers[0].locked = true;
    let mut deck = Deck::default();
    deck.create(false).unwrap();
    deck.selected = 1;
    deck.scenes = vec![main, slides, donor];
    deck.validate().unwrap();
    (deck, old, new)
}

fn measure(file: &Path, rate: Rate, origin: u64, cut: u64, canvas: Canvas) -> Value {
    let tall = canvas == Canvas::Portrait;
    let placement::Frames {
        size: [w, h],
        counts,
        gaps,
        rgb,
    } = placement::decode(file, rate, tall);
    let mut red = 0;
    let mut before = 0;
    let mut after = 0;
    for (i, frame) in rgb.chunks_exact(w * h * 3).enumerate() {
        let pixels = frame.as_chunks::<3>().0;
        let at = |x: usize, y: usize| pixels[(y * h / 100) * w + x * w / 100];
        red += pixels
            .iter()
            .filter(|p| p[0] > 163 && p[1] < 88 && p[2] < 88)
            .count();
        let block = |x, y| at(x, y).iter().all(|&v| v < 24);
        let green = |x, y| at(x, y)[1] > 140 && at(x, y)[0] < 82;
        let blue = |x, y| at(x, y)[2] > 150 && at(x, y)[1] < 108;
        let next = origin + i as u64 * (rate.samples() as u64) >= cut;
        assert!(block(50, 50), "unmasked frame {i} on {canvas:?}");
        if next {
            assert!(
                blue(20, 50) && blue(80, 50),
                "old pixels on {canvas:?} at {i}"
            );
            after += 1;
        } else {
            assert!(
                green(20, 50) && green(80, 50),
                "changed before take on {canvas:?} at {i}"
            );
            before += 1;
        }
    }
    assert_eq!(red, 0);
    assert!(before > 20 && after > rate.fps() * 14 / 10);
    json!({"canvas":canvas,"origin_48k":origin,"size":[w,h],"frames":counts[0],
        "aac_packets":counts[1],"max_pts_error_us":gaps,"before":before,"after":after,
        "red_pixels":red})
}

fn run(rate: Rate) -> Value {
    let (dir, _, mut panel) = prepare(&format!("image-replace-{}", rate.fps()));
    let root = background::root();
    let store = ImageStore::new(&root);
    let (deck, old, new) = fixture(&dir, &store);
    let mut desk = PlacementDesk::with_deck(&root, deck.clone());
    desk.wait_image_job();
    assert!(desk.editor.ready().is_some());
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|s| s.local_addr().unwrap().to_string());
    drop(ports);
    panel.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    panel.profile.rate = rate;
    panel.open = true;
    panel.recording.as_mut().unwrap().clean = true;
    let record = if rate == Rate::Fps30 {
        Canvas::Portrait
    } else {
        Canvas::Landscape
    };
    panel.recording.as_mut().unwrap().canvas = Some(record);
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut panel, &desk.editor);
    let first = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1300
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|o| o["state"] == "sending"))
    });
    assert_eq!(first["recording"]["clean"], true);
    for label in [
        "批量换图…",
        "选中全部未锁定引用",
        "使用房间图片",
        "Donor #3 · 图层 1",
    ] {
        desk.click(label);
    }
    desk.wait_image_job();
    desk.click("检查并预览换图");
    desk.wait_image_job();
    assert!(desk.replacement_checked());
    assert!(desk.saves.is_empty() && desk.editor.pending() && desk.editor.ready().is_none());
    press(&mut panel, &mut desk.editor, egui::Key::F9, true);
    thread::sleep(Duration::from_millis(380));
    assert_eq!(
        panel.active.as_ref().unwrap().state().snapshot["scene"]["version"],
        0
    );
    desk.click("确认应用换图");
    desk.wait_image_job();
    assert_eq!(desk.saves.len(), 1);
    let saved = &desk.saves[0];
    assert_eq!(saved.scenes[2], deck.scenes[2]);
    assert!(store.stage_existing(&old).is_ok());
    for scene in &saved.scenes[..2] {
        let keys = scene
            .layers
            .iter()
            .flat_map(|l| l.image_digests())
            .collect::<Vec<_>>();
        assert_eq!(keys, [new.as_str(), new.as_str()]);
    }
    assert_eq!(desk.editor.ready().unwrap(), &saved.scenes[0]);
    assert_eq!(
        saved.scenes[0].masks_for(&saved.scenes[0].layers[2]),
        [COVER]
    );
    desk.click("Loop");
    desk.wait_image_job();
    let ready = desk.editor.ready().unwrap();
    assert_eq!(ready.id, 2);
    let Input::Slideshow { show } = &ready.layers[1].input else {
        panic!()
    };
    assert_eq!(
        [show.slides[0].duration_ms, show.slides[1].duration_ms],
        [600, 800]
    );
    let package = dir.join("split.orange-scene");
    store.export_scene(ready, &package).unwrap();
    assert_eq!(
        ImageStore::new(&dir.join("transferred"))
            .import_scene(&package)
            .unwrap(),
        *ready
    );
    preload::click(&mut panel, &mut desk.editor, "预载预览素材");
    assert_eq!(
        preload::ready(panel.active.as_ref().unwrap())["scene"]["version"],
        0
    );
    press(&mut panel, &mut desk.editor, egui::Key::F9, true);
    let cut = wait(panel.active.as_ref().unwrap(), |s| {
        s["scene"]["id"] == 2 && s["scene"]["pending"] == false
    });
    assert_eq!(cut["scene"]["version"], 1);
    let at = cut["scene"]["sample_48k"].as_u64().unwrap();
    thread::sleep(Duration::from_millis(1850));
    let done = panel.active.as_ref().unwrap().state().snapshot;
    assert_eq!(done["recording"]["state"], "recording");
    for i in 0..2 {
        assert_eq!(
            first["destinations"][i]["connection"],
            done["destinations"][i]["connection"]
        );
        assert_eq!(done["destinations"][i]["quality"]["retries"], 0);
    }
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |i: usize| {
        first["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let outputs = [
        measure(
            &dir.join("wide.flv"),
            rate,
            origin(0),
            at,
            Canvas::Landscape,
        ),
        measure(&dir.join("tall.flv"), rate, origin(1), at, Canvas::Portrait),
        measure(&files[0], rate, 0, at, record),
    ];
    json!({"fps":rate.fps(),"cut_48k":at,"replacement_saves":1,"references":4,
        "same_connections":true,"early_take_blocked":true,"round_trip":true,
        "locked_donor_unchanged":true,"durations_ms":[600,800],"outputs":outputs})
}

#[test]
#[ignore = "packaged workers, isolated test profile, two local receivers and FFmpeg"]
fn reviewed_room_image_swap_waits_for_take_and_keeps_masks() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        eprintln!("Room image replacement evidence {}", run(rate));
    }
}

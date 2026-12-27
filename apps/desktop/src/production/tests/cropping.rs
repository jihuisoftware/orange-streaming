//! Exercise cropping through the shared editor, native playout and two
//! independent RTMP receivers. Every source and endpoint belongs to the test.
use super::*;
use crate::relay::scenes::PlacementDesk;
use orange_program::scene::{Input, Rect, Scene, effects::Rotation, media::Clip};
use std::path::Path;

const MASK: Rect = Rect {
    x: 440,
    y: 380,
    w: 120,
    h: 240,
};

fn source(dir: &Path, store: &ImageStore, video: bool) -> Deck {
    let png = dir.join("source.png");
    let frame = image::RgbImage::from_fn(800, 400, |x, y| {
        let red = !(60..740).contains(&x)
            || !(12..388).contains(&y)
            || ((364..436).contains(&x) && (160..240).contains(&y));
        image::Rgb(if red {
            [240, 18, 10]
        } else if y < 136 {
            [225, 210, 22]
        } else if x < 400 {
            [22, 194, 53]
        } else {
            [26, 67, 205]
        })
    });
    frame.save(&png).unwrap();
    let input = if video {
        let mp4 = dir.join("source.mp4");
        let status = Command::new(
            path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)),
        )
        .args([
            "-v",
            "error",
            "-nostdin",
            "-loop",
            "1",
            "-framerate",
            "25",
            "-i",
        ])
        .arg(&png)
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=713:sample_rate=48000:duration=8",
            "-t",
            "8",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-preset",
            "ultrafast",
            "-g",
            "25",
            "-c:a",
            "aac",
            "-n",
        ])
        .arg(&mp4)
        .status()
        .unwrap();
        assert!(status.success());
        let mut clip = Clip::new(store.import_clip(&mp4).unwrap());
        clip.repeat = true;
        Input::Media { clip }
    } else {
        Input::Image {
            digest: store.import_file(&png).unwrap(),
            stretch: false,
        }
    };
    let mut next = Scene::new(2, "Source".into());
    next.background = [42, 42, 42];
    next.add(input).unwrap();
    next.layers[0].masks.push(MASK);
    next.layers[0].portrait.effects.rotation = Rotation::Right;
    let mut deck = Deck::default();
    deck.scenes[1] = next;
    deck.selected = 2;
    deck
}

fn verify(file: &Path, rate: Rate, origin: u64, cut: u64, tall: bool, crop: Rect) -> Value {
    let placement::Frames {
        size: [w, h],
        counts,
        gaps,
        rgb,
    } = placement::decode(file, rate, tall);
    let mut expected = [
        (f64::from(MASK.x) - f64::from(crop.x)) / f64::from(crop.w),
        (f64::from(MASK.y) - f64::from(crop.y)) / f64::from(crop.h),
        (f64::from(MASK.x + MASK.w) - f64::from(crop.x)) / f64::from(crop.w),
        (f64::from(MASK.y + MASK.h) - f64::from(crop.y)) / f64::from(crop.h),
    ];
    if tall {
        expected = [1. - expected[3], expected[0], 1. - expected[1], expected[2]];
    }
    let mut switched = None;
    let mut worst = 0.;
    let mut red = 0;
    let mut darkest = 0;
    for (i, frame) in rgb.chunks_exact(w * h * 3).enumerate() {
        let data = frame.as_chunks::<3>().0;
        let at = |x: usize, y: usize| data[(y * h / 100) * w + x * w / 100];
        if origin + i as u64 * (rate.samples() as u64) < cut {
            assert!(
                data.iter()
                    .all(|&[r, g, b]| r > 70 && r < 148 && g < 95 && b > 138),
                "early change {i}"
            );
            continue;
        }
        switched.get_or_insert(i);
        let (green, blue, yellow) = if tall {
            (at(50, 20), at(50, 80), at(90, 50))
        } else {
            (at(20, 50), at(80, 50), at(50, 10))
        };
        assert!(
            green[1] > 145
                && green[0] < 80
                && blue[2] > 140
                && blue[1] < 112
                && yellow[0] > 170
                && yellow[1] > 150,
            "orientation {i} tall={tall} {green:?} {blue:?} {yellow:?}"
        );
        let mut mask = [w, h, 0, 0];
        let mut black = 0;
        for (index, &[r, g, b]) in data.iter().enumerate() {
            if r > 163 && g < 88 && b < 88 {
                red += 1;
            }
            if r.max(g).max(b) < 20 {
                let (x, y) = (index % w, index / w);
                mask[0] = mask[0].min(x);
                mask[1] = mask[1].min(y);
                mask[2] = mask[2].max(x + 1);
                mask[3] = mask[3].max(y + 1);
                black += 1;
            }
        }
        assert!(black > 1000, "missing mask {i}");
        darkest = darkest.max(black);
        for ((v, position), extent) in mask.into_iter().zip(expected).zip([w, h, w, h]) {
            worst = f64::max(worst, (v as f64 - position * extent as f64).abs());
        }
        assert!(
            worst <= 3.,
            "mask displacement {worst} at {i}: {mask:?} vs {expected:?}"
        );
    }
    assert_eq!(red, 0);
    let first = switched.unwrap();
    assert!(first >= 15 && counts[0] - first > 20);
    let sound =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-v", "error", "-nostdin", "-xerror", "-i"])
            .arg(file)
            .args(["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"])
            .output()
            .unwrap();
    assert!(sound.status.success());
    let samples = sound.stdout.as_chunks::<2>().0;
    let peak = |s: &[[u8; 2]]| {
        s.iter()
            .map(|v| i16::from_le_bytes(*v).unsigned_abs())
            .max()
            .unwrap()
    };
    let boundary = (cut - origin) as usize;
    let prior = peak(&samples[..boundary - 4800]);
    let after = peak(&samples[boundary + 4800..]);
    assert!(prior < 20);
    if rate == Rate::Fps25 {
        assert!(after > 900);
    } else {
        assert!(after < 20);
    }
    json!({"portrait":tall,"origin_48k":origin,"frames":counts[0],"aac_packets":counts[1],
        "first_new_frame":first,"max_pts_error_us":gaps,"red_pixels":red,"max_black_pixels":darkest,
        "max_mask_edge_error":worst,"scaled_size":[w,h],"before_peak":prior,"after_peak":after})
}

fn run(rate: Rate) -> Value {
    let video = rate == Rate::Fps25;
    let (dir, _, mut panel) = prepare(&format!("crop-{}", rate.fps()));
    let root = background::root();
    let store = ImageStore::new(&root);
    let inputs = dir.join("inputs");
    fs::create_dir(&inputs).unwrap();
    let deck = source(&inputs, &store, video);
    let mut desk = PlacementDesk::with_deck(&root, deck.clone());
    desk.await_crop_source();
    let mut initial = Deck::default();
    initial.scenes[0] = Scene::new(1, "Holding".into());
    initial.scenes[0].background = [105, 51, 181];
    let current = Editor::with_assets(initial, Ok(ImageStore::new(&root))).independent();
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
    panel.recording.as_mut().unwrap().canvas = Some(if video {
        Canvas::Landscape
    } else {
        Canvas::Portrait
    });
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut panel, &current);
    let before = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1000
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|o| o["state"] == "sending"))
    });
    assert_eq!(before["recording"]["clean"], true);
    desk.click("画布裁剪");
    desk.crop_drag([0.1, 0.05], [0.9, 0.95]);
    desk.click("预览裁剪");
    assert!(desk.saves.is_empty() && desk.editor.ready().is_none());
    press(&mut panel, &mut desk.editor, egui::Key::F9, true);
    thread::sleep(Duration::from_millis(400));
    assert_eq!(
        panel.active.as_ref().unwrap().state().snapshot["scene"]["version"],
        0
    );
    desk.click("应用裁剪");
    desk.await_crop_source();
    let wide_crop = desk.editor.ready().unwrap().layers[0].landscape.crop;
    assert!(wide_crop.x.abs_diff(100) <= 5 && wide_crop.y.abs_diff(50) <= 5);
    desk.click(Canvas::Portrait.label());
    desk.await_crop_source();
    desk.click("画布裁剪");
    desk.crop_drag([0.25, 0.2], [0.75, 0.8]);
    desk.click("预览裁剪");
    desk.click("应用裁剪");
    desk.await_crop_source();
    for button in ["画布裁剪", "匹配图层", "预览裁剪", "应用裁剪"] {
        desk.click(button);
    }
    desk.await_crop_source();
    assert_eq!(desk.saves.len(), 3);
    let ready = desk.editor.ready().unwrap();
    let tall_crop = ready.layers[0].portrait.crop;
    assert!(tall_crop.x.abs_diff(278) <= 6 && tall_crop.y.abs_diff(250) <= 6);
    let mut expected = deck.current().clone();
    expected.layers[0].landscape.crop = wide_crop;
    expected.layers[0].portrait.crop = tall_crop;
    assert_eq!(ready, &expected);
    let file = dir.join("crop.orange-scene");
    store.export_scene(ready, &file).unwrap();
    assert_eq!(
        ImageStore::new(&dir.join("transfer"))
            .import_scene(&file)
            .unwrap(),
        expected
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
    thread::sleep(Duration::from_millis(1420));
    let done = panel.active.as_ref().unwrap().state().snapshot;
    assert_eq!(done["recording"]["state"], "recording");
    for i in 0..2 {
        assert_eq!(
            before["destinations"][i]["connection"],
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
        before["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let outputs = [
        verify(&dir.join("wide.flv"), rate, origin(0), at, false, wide_crop),
        verify(&dir.join("tall.flv"), rate, origin(1), at, true, tall_crop),
        verify(
            &files[0],
            rate,
            0,
            at,
            !video,
            if video { wide_crop } else { tall_crop },
        ),
    ];
    json!({"fps":rate.fps(),"video":video,"landscape":wide_crop,"portrait":tall_crop,"cut_48k":at,
        "round_trip":true,"preview_held":true,"early_take_blocked":true,"connections_kept":true,
        "clean_recording":true,"outputs":outputs})
}

#[test]
#[ignore = "local test receivers, packaged workers, FFmpeg and an isolated output profile"]
fn crop_windows_reach_both_receivers_after_confirmation() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        eprintln!("Crop evidence {}", run(rate));
    }
}

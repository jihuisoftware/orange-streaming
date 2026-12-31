use super::*;

#[test]
fn live_ticker_inherits_origin_and_duration_rules() {
    let mut ticker = Ticker {
        spec: Spec {
            text: "Test".into(),
            seconds: 0,
            ..Default::default()
        },
        direction: Direction::Left,
        reply: false,
    };
    assert!(ticker.validate(None).is_err());
    ticker.spec.seconds = 120;
    assert!(ticker.validate(None).is_ok());
    let source = Some(Origin {
        target: 1,
        connection: 1,
    });
    ticker.spec.title = super::super::QUESTION.into();
    assert!(ticker.validate(source).is_err());
    ticker.spec.seconds = 30;
    assert!(ticker.validate(source).is_ok());
    ticker.reply = true;
    assert!(ticker.validate(source).is_err());
    ticker.spec.title = "主播回复".into();
    assert!(ticker.validate(source).is_ok());
    assert!(ticker.validate(None).is_err());
    assert!(
        ticker
            .validate(Some(Origin {
                target: 0,
                connection: 1
            }))
            .is_err()
    );
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn live_ticker_preview_and_output_match_frame_for_frame_in_both_directions() {
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        for direction in [Direction::Left, Direction::Right] {
            let spec = Spec {
                title: "观众提问".into(),
                text: "A question 直播间".into(),
                seconds: 3,
                ..Default::default()
            };
            let card = Graphic::build_ticker(&spec, direction, canvas, Resolution::P540).unwrap();
            let strip = card.strip.as_ref().unwrap();
            let total = spec.duration().unwrap();
            // A longer narration keeps the letters moving through its tail.
            assert_eq!(
                strip.offset(total, Some(2 * total)),
                strip.offset(total / 2, None)
            );
            let edges = [strip.offset(0, None), strip.offset(total, None)];
            let expected = [strip.width as isize, -(strip.body.width() as isize)];
            assert_eq!(
                edges,
                if direction == Direction::Left {
                    expected
                } else {
                    [expected[1], expected[0]]
                }
            );
            let mut pixels = vec![0; card.width as usize * card.height as usize * 4];
            let mut last = strip.offset(0, None);
            let mut seen = false;
            for ms in (0..=3000).step_by(40) {
                let at = ms * 48;
                let now = strip.offset(at, None);
                assert!(if direction == Direction::Left {
                    now <= last
                } else {
                    now >= last
                });
                last = now;
                pixels.fill(0);
                card.paint(&mut pixels, at, Some(total));
                let (y, image) = card.ticker_preview(at).unwrap();
                if !(FADE_SAMPLES..=total - FADE_SAMPLES).contains(&at) {
                    continue;
                }
                assert_eq!(y, card.y);
                let mut bright = 0;
                for (x, row, px) in image.enumerate_pixels() {
                    if px[3] == 0 {
                        continue;
                    }
                    let i = ((y + row) * card.width + card.x + x) as usize * 4;
                    assert_eq!(pixels[i..i + 4], px.0);
                    if (x as usize) < strip.left {
                        assert_eq!(px, card.image.get_pixel(x, row));
                    }
                    if px[0] > 215 && px[1] > 215 && px[2] > 215 {
                        bright += 1;
                    }
                }
                seen |= bright > 80;
            }
            assert!(seen);
            assert!(
                card.ticker_preview(total)
                    .unwrap()
                    .1
                    .pixels()
                    .all(|p| p[3] == 0)
            );
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn live_ticker_maximum_text_stays_within_its_caption_reservation() {
    let spec = Spec {
        title: "观".repeat(16),
        text: "播".repeat(72),
        seconds: 30,
        ..Default::default()
    };
    for resolution in Resolution::ALL {
        for canvas in [Canvas::Landscape, Canvas::Portrait] {
            let g = Graphic::build_ticker(&spec, Direction::Left, canvas, resolution).unwrap();
            let mut frame = vec![0; (g.width * g.height * 4) as usize];
            let reserved = g.occupied_rows();
            let stride = g.width as usize * 4;
            let mut middle = None;
            for sample in [1, 720_000, 1_439_999, 0, 720_000] {
                frame.fill(0);
                g.paint(&mut frame, sample, spec.duration());
                assert!(frame[..reserved.start * stride].iter().all(|v| *v == 0));
                assert!(frame[reserved.end * stride..].iter().all(|v| *v == 0));
                if sample == 720_000 {
                    if let Some(previous) = &middle {
                        assert!(previous == &frame);
                    } else {
                        middle = Some(frame.clone());
                    }
                }
            }
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn live_ticker_does_not_mutate_the_scene_or_its_clean_view() {
    use crate::scene::{Compositor, ImageStore};
    let temp = tempfile::tempdir().unwrap();
    let store = ImageStore::new(temp.path());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/templates/Moonlight.orange-scene");
    let mut scene = store.import_scene(&path).unwrap();
    // Leave the lower safe area clear in both example compositions.
    scene.layers.truncate(10);
    scene.layers[9].portrait.bounds.y = 778;
    scene.validate().unwrap();
    let spec = Spec {
        title: "直播预告".into(),
        text: "下一站，去宠物街看小猫！".into(),
        seconds: 10,
        ..Default::default()
    };
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        let mut mixer = Compositor::prepare(&scene, canvas, false).unwrap();
        let [w, h] = mixer.size();
        let mut frame = vec![0; w * h * 4];
        mixer.render(134_400, &mut frame);
        let mut clean = frame.clone();
        mixer.clean_frame(&mut clean);
        let original = clean.clone();
        let g = Graphic::build_ticker(&spec, Direction::Left, canvas, Resolution::P720).unwrap();
        g.paint(&mut frame, 240_000, spec.duration());
        mixer.clean_frame(&mut clean);
        assert!(clean == original && frame != clean);
        if let Some(folder) = std::env::var_os("ORANGE_TICKER_PREVIEWS") {
            let output =
                std::path::PathBuf::from(folder).join(format!("live-ticker-{}.png", canvas.key()));
            assert!(!output.exists());
            image::save_buffer(output, &frame, w as u32, h as u32, image::ColorType::Rgba8)
                .unwrap();
        }
    }
}

use super::*;
use orange_program::scene::{
    ImageStore, Input,
    capture::{Kind, Target},
};
use std::time::Duration;

#[test]
fn captured_targets_are_replaced_and_unavailable_images_do_not_reuse_an_old_pair() {
    let mut deck = Deck::default();
    let scene = &mut deck.scenes[0];
    scene.layers.clear();
    scene.tone = false;
    scene
        .add(Input::Capture {
            source: Kind::Window,
            standby_on_loss: true,
            stretch: false,
            target: Some(Target::Window {
                handle: 101,
                process: 789,
                thread: 123,
                class: "private-fixture".into(),
            }),
        })
        .unwrap();
    scene.layers[0].video_delay_ms = 120;
    scene.layers[0]
        .masks
        .push(orange_program::scene::Rect::FULL);
    scene.layers[0].portrait.visible = false;
    let sources = [Source::Saved(1), Source::Saved(2)];
    let pair = Pair::select(&deck, sources, Resolution::P720, false).unwrap();
    assert!(pair.placeholders);
    assert_eq!(pair.scenes[0].layers[0].video_delay_ms, 0);
    assert_eq!(pair.scenes[0].mask_count(), 0);
    assert_eq!(deck.scenes[0].mask_count(), 1);
    assert!(pair.scenes[0].bindings().is_empty());
    assert_eq!(deck.scenes[0].bindings().len(), 1);
    let frames = pair
        .build(Err("test with no library"), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(frames.canvases[0].old.size, [320, 180]);
    assert_eq!(frames.canvases[1].old.size, [180, 320]);
    assert_eq!(&frames.canvases[0].old.pixels[..3], &[40, 91, 150]);
    assert_eq!(
        &frames.canvases[1].old.pixels[..3],
        &deck.scenes[0].background
    );
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut loader = Loader::default();
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    loader.pending = Some(Pending {
        key: pair,
        rx,
        stop: stop.clone(),
    });
    deck.scenes[0]
        .add(Input::Image {
            digest: "ab".repeat(32),
            stretch: false,
        })
        .unwrap();
    let wanted = Pair::select(&deck, sources, Resolution::P720, false).unwrap();
    let store = Ok(ImageStore::new(root.path()));
    assert!(loader.poll(&ctx, wanted.clone(), store.clone()).is_none());
    assert!(stop.load(Ordering::Acquire));
    assert!(tx.send(Ok(frames)).is_ok());
    assert!(loader.poll(&ctx, wanted.clone(), store.clone()).is_none());
    assert!(loader.ready.is_none());
    let end = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        if let Some(r) = loader.poll(&ctx, wanted.clone(), store.clone()) {
            assert!(r.is_err());
            break;
        }
        assert!(std::time::Instant::now() < end);
        std::thread::sleep(Duration::from_millis(2));
    }
    loader.discard();
    assert!(loader.ready.is_none());
    deck.scenes.remove(0);
    assert!(Pair::select(&deck, sources, Resolution::P720, false).is_err());
}

#[test]
fn every_preview_matches_the_programme_painter_for_both_canvases_at_both_rates() {
    let mut deck = Deck::default();
    for (i, scene) in deck.scenes.iter_mut().enumerate() {
        scene.layers.clear();
        scene.tone = false;
        scene.background = if i == 0 {
            [235, 81, 22]
        } else {
            [20, 161, 224]
        };
    }
    let mut frames = Pair::select(
        &deck,
        [Source::Saved(1), Source::Saved(2)],
        Resolution::P540,
        false,
    )
    .unwrap()
    .build(Err("no images"), &AtomicBool::new(false))
    .unwrap();
    for rate in [Rate::Fps25, Rate::Fps30] {
        for effect in Effect::ALL {
            let spec = Transition {
                effect,
                duration_ms: if effect == Effect::Cut { 0 } else { 520 },
            };
            let last = super::super::Playhead::last(spec, rate);
            for pair in &mut frames.canvases {
                for frame in [last, 0, last / 2, last - 1, 0, last] {
                    pair.render(spec, frame, rate);
                    let mut want = pair.next.pixels.clone();
                    if frame == 0 {
                        want.copy_from_slice(&pair.old.pixels);
                    } else {
                        spec.paint_at(
                            frame * rate.samples() as u64,
                            pair.old.size[0],
                            &pair.old.pixels,
                            &mut want,
                            rate,
                        );
                    }
                    assert!(pair.mixed == want);
                }
            }
        }
    }
}

#[test]
fn missing_or_hidden_media_can_still_be_rehearsed_without_opening_files() {
    use orange_program::scene::media::{Clip, Format, MediaFile};
    let mut deck = Deck::default();
    let scene = &mut deck.scenes[0];
    for format in [Format::Mp4, Format::Wav] {
        scene
            .add(Input::Media {
                clip: Clip::new(MediaFile {
                    digest: "aa".repeat(32),
                    format,
                }),
            })
            .unwrap();
    }
    let sources = [Source::Saved(1), Source::Saved(2)];
    let stop = AtomicBool::new(false);
    let masked = Pair::select(&deck, sources, Resolution::P720, false).unwrap();
    assert!(masked.has_video && masked.placeholders && masked.scenes[0].clips().next().is_none());
    assert!(masked.build(Err("no store"), &stop).is_ok());
    let with_video = Pair::select(&deck, sources, Resolution::P720, true).unwrap();
    assert!(with_video.build(Err("no store"), &stop).is_err());
    deck.scenes[0].layers[1].landscape.visible = false;
    deck.scenes[0].layers[1].portrait.opacity = 0;
    deck.scenes[0].layers[1]
        .masks
        .push(orange_program::scene::Rect::FULL);
    let hidden = Pair::select(&deck, sources, Resolution::P720, true).unwrap();
    assert!(!hidden.has_video);
    assert!(hidden.build(Err("no store"), &stop).is_ok());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
#[ignore = "requires FFmpeg to generate one silent synthetic MP4"]
fn a_verified_local_video_provides_the_first_frame_on_both_canvases() {
    use orange_program::scene::media::Clip;
    let dir = tempfile::tempdir().unwrap();
    let mp4 = dir.path().join("colour.mp4");
    let tools = std::path::PathBuf::from(std::env::var_os("FFMPEG_BIN").unwrap());
    let output =
        std::process::Command::new(tools.join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=red:s=960x540:r=25:d=2,drawbox=x=0:y=0:w=iw:h=ih:color=blue:t=fill:enable='gte(t,1)'",
                "-an",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&mp4)
            .output()
            .unwrap();
    assert!(output.status.success());
    let store = ImageStore::new(dir.path());
    let key = store.import_clip(&mp4).unwrap();
    let poster = orange_capture::player::video_poster(&store, &key).unwrap();
    assert_eq!(poster.dimensions(), (480, 270));
    let mut deck = Deck::default();
    for scene in &mut deck.scenes {
        scene.layers.clear();
        scene.tone = false;
        scene
            .add(Input::Media {
                clip: Clip::new(key.clone()),
            })
            .unwrap();
    }
    let pair = Pair::select(
        &deck,
        [Source::Saved(1), Source::Saved(2)],
        Resolution::P720,
        true,
    )
    .unwrap();
    assert!(pair.has_video && !pair.placeholders);
    let stop = AtomicBool::new(false);
    let preview = pair.build(Ok(store.clone()), &stop).unwrap();
    for pair in preview.canvases {
        assert_eq!(pair.old.pixels, pair.next.pixels);
        let [w, h] = pair.old.size;
        let pixel = pair.old.pixels.as_chunks::<4>().0[h / 2 * w + w / 2];
        assert!(pixel[0] > 220 && pixel[1] < 20 && pixel[2] < 20 && pixel[3] == 255);
    }
    // A poster can be shared while each prepared scene keeps its own
    // exclusions. Compositing the first one must not alter the source.
    let mut hidden = Clip::new(key.clone());
    // This can never be decoded. Its mask must still protect the sibling.
    hidden.trim.start_ms = 10_000;
    deck.scenes[0].add(Input::Media { clip: hidden }).unwrap();
    let owner = deck.scenes[0].layers.last_mut().unwrap();
    owner.landscape.visible = false;
    owner.portrait.visible = false;
    owner.masks.push(orange_program::scene::Rect::FULL);
    let masked = Pair::select(
        &deck,
        [Source::Saved(1), Source::Saved(2)],
        Resolution::P720,
        true,
    )
    .unwrap()
    .build(Ok(store.clone()), &stop)
    .unwrap();
    for pair in masked.canvases {
        let [w, h] = pair.old.size;
        let centre = h / 2 * w + w / 2;
        assert_eq!(pair.old.pixels.as_chunks::<4>().0[centre], [0, 0, 0, 255]);
        assert!(pair.next.pixels.as_chunks::<4>().0[centre][0] > 220);
    }
    deck.scenes[0].layers.pop();

    // A different excerpt of the same file must not reuse the prior poster.
    if let Input::Media { clip } = &mut deck.scenes[1].layers[0].input {
        clip.trim.start_ms = 1300;
    }
    let trimmed = Pair::select(
        &deck,
        [Source::Saved(1), Source::Saved(2)],
        Resolution::P720,
        true,
    )
    .unwrap();
    let preview = trimmed.build(Ok(store.clone()), &stop).unwrap();
    for pair in preview.canvases {
        let [w, h] = pair.old.size;
        let i = h / 2 * w + w / 2;
        assert!(pair.old.pixels.as_chunks::<4>().0[i][0] > 220);
        assert!(pair.next.pixels.as_chunks::<4>().0[i][2] > 220);
    }
    std::fs::write(store.media_path(&key).unwrap(), b"invalid contents").unwrap();
    assert!(pair.build(Ok(store), &stop).is_err());
}

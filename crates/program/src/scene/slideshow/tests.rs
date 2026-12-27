use super::*;
use crate::{
    canvas::Canvas,
    scene::{
        Compositor, Deck, ImageStore, Rect, Scene,
        blueprint::{Binding, Blueprint, Role},
        capture::Frames,
        effects::Rotation,
        motion::Clock,
    },
};
use image::{Rgba, RgbaImage};
use std::path::Path;

fn show(digests: &[String]) -> Show {
    Show {
        slides: digests
            .iter()
            .enumerate()
            .map(|(i, key)| Slide {
                digest: key.clone(),
                duration_ms: 500 + i as u32 * 250,
            })
            .collect(),
        ..Default::default()
    }
}
fn sample() -> Show {
    show(&["a".repeat(64), "b".repeat(64), "c".repeat(64)])
}

#[test]
fn slideshow_end_uses_exact_samples_and_a_paused_anchor_has_no_deadline() {
    use crate::scene::{
        playlist::{Hold, delay_fits},
        transition::{Effect, Transition},
    };
    let mut list = sample();
    list.slides[0].duration_ms = 501;
    list.end = End::Hold;
    let duration_ms = list.duration_ms();
    let hold = Hold::SlideshowEnd {
        layer: 1,
        duration_ms,
    };
    let mut s = Scene::new(1, "Demo".into());
    s.add(Input::Slideshow { show: list.clone() }).unwrap();
    assert!(hold.supports(&s));
    assert!(
        !Hold::SlideshowEnd {
            layer: 1,
            duration_ms: 499
        }
        .valid()
    );
    assert!(
        !Hold::SlideshowEnd {
            layer: 1,
            duration_ms: 14_400_001
        }
        .valid()
    );
    let tr = Transition {
        effect: Effect::Dissolve,
        duration_ms: 1280,
    };
    assert!(delay_fits(0, hold, tr, false));
    assert!(!delay_fits(1, hold, tr, false));
    let a = list.initial();
    let paused = a.change(&list, 1777, Action::Pause).unwrap();
    assert_eq!(paused.deadline(duration_ms), None);
    let remain = u64::from(duration_ms) * 48 - 1777;
    assert_eq!(paused.remaining(9_000_000, duration_ms), remain);
    let resumed = paused.change(&list, 123_000, Action::Resume).unwrap();
    assert_eq!(resumed.deadline(duration_ms), Some(123_000 + remain));
    let jumped = resumed
        .change(&list, 124_000, Action::Jump { page: 3 })
        .unwrap();
    assert_eq!(jumped.deadline(duration_ms), Some(172_000));
    let restart = jumped.change(&list, 130_000, Action::Restart).unwrap();
    assert_eq!(
        restart.deadline(duration_ms),
        Some(130_000 + u64::from(duration_ms) * 48)
    );
    s.layers[0].landscape.visible = false;
    s.layers[0].portrait.opacity = 0;
    assert!(!hold.supports(&s));
    s.layers[0].landscape.visible = true;
    list.end = End::Loop;
    s.layers[0].input = Input::Slideshow { show: list };
    assert!(!hold.supports(&s));
}
#[test]
fn slideshow_end_keeps_the_legacy_unlinked_transport_wire_format() {
    let raw =
        serde_json::json!({"version":7,"gate":2,"layer":4,"revision":3,"action":{"kind":"pause"}});
    let mut edit: Edit = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(edit.link, Link::Free);
    assert_eq!(serde_json::to_value(edit).unwrap(), raw);
    edit.link = Link::Playlist {
        run: 8,
        final_hold: true,
    };
    let saved = serde_json::to_value(edit).unwrap();
    assert_eq!(saved["link"]["final_hold"], true);
    assert_ne!(saved, raw);
    let history = serde_json::json!({"version":7,"layer":4,"revision":4,"action":{"kind":"pause"},
        "applied":true,"sample_48k":1920,"page":2,"total":3,"paused":true});
    let mut restored: Event = serde_json::from_value(history.clone()).unwrap();
    assert!(restored.valid());
    assert_eq!(serde_json::to_value(restored).unwrap(), history);
    restored.link = Link::Playlist {
        run: 0,
        final_hold: true,
    };
    assert!(!restored.valid());
}

#[test]
fn slideshow_uses_exact_sample_boundaries_and_preserves_partial_holds() {
    let mut s = sample();
    s.validate().unwrap();
    assert_eq!(s.duration_ms(), 2250);
    for (t, idx, left) in [
        (0, 0, 500),
        (23999, 0, 1),
        (24000, 1, 750),
        (59999, 1, 1),
        (60000, 2, 1000),
        (108000, 0, 500),
    ] {
        let pos = s.at(t).unwrap();
        assert_eq!((pos.index, pos.remaining_ms), (idx, left));
        assert!(!pos.finished);
    }
    assert_eq!(s.at(u64::MAX), s.at(u64::MAX % 108000));
    let a = s.initial().change(&s, 23999, Action::Pause).unwrap();
    assert!(a.paused);
    assert!(a.change(&s, 24000, Action::Pause).is_none());
    let b = a.change(&s, 2_000_000, Action::Resume).unwrap();
    assert_eq!(s.at(b.elapsed(2_000_000)).unwrap().index, 0);
    assert_eq!(s.at(b.elapsed(2_000_001)).unwrap().index, 1);
    for end in [End::Hide, End::Hold] {
        s.end = end;
        assert!(!s.at(107999).unwrap().finished);
        let p = s.at(108000).unwrap();
        assert!(p.finished && p.remaining_ms == 0 && p.index == 2);
        assert_eq!(p.hidden, end == End::Hide);
        assert!(s.initial().change(&s, 108000, Action::Pause).is_none());
        assert_eq!(
            s.initial()
                .change(&s, 108000, Action::Restart)
                .unwrap()
                .elapsed(108000),
            0
        );
    }
    s.start_paused = true;
    let manual = s.initial();
    for page in [0, 4, 255] {
        assert!(manual.change(&s, 40, Action::Jump { page }).is_none());
    }
    let j = manual.change(&s, 100, Action::Jump { page: 2 }).unwrap();
    assert!(j.paused);
    assert_eq!(j.elapsed(u64::MAX), 24000);
    assert!(!j.change(&s, 240, Action::Restart).unwrap().paused);
}

#[test]
fn slideshow_rejects_malformed_pages_and_excess_scene_totals() {
    assert!(Show::default().validate().is_err());
    for ms in [0, 499, 600001, u32::MAX] {
        let mut bad = sample();
        bad.slides[1].duration_ms = ms;
        assert!(bad.validate().is_err());
    }
    let mut invalid = sample();
    invalid.slides[2].digest = "../other.png".into();
    assert!(invalid.validate().is_err());
    let mut scene = Scene::new(1, "Max".into());
    for _ in 0..8 {
        scene.add(Input::Slideshow { show: sample() }).unwrap();
    }
    scene.validate().unwrap();
    scene.add(Input::Slideshow { show: sample() }).unwrap();
    assert!(scene.validate().is_err());
}

fn assets(dir: &Path) -> (ImageStore, Vec<String>) {
    let store = ImageStore::new(dir);
    let files = [
        (80, 20, [255, 0, 0, 255]),
        (20, 80, [0, 255, 0, 255]),
        (32, 32, [0, 0, 240, 128]),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (w, h, c))| {
        let path = dir.join(format!("private-image-{i}.png"));
        RgbaImage::from_pixel(w, h, Rgba(c)).save(&path).unwrap();
        path
    })
    .collect::<Vec<_>>();
    let mut corrupt = files.clone();
    corrupt.push(dir.join("broken.jpg"));
    assert!(store.import_images(&corrupt).is_err());
    assert!(!dir.join("scene-images").exists());
    let digests = store.import_images(&files).unwrap();
    (store, digests)
}

#[test]
fn slideshow_recomputes_letterboxing_alpha_masks_and_visibility_without_ghosts() {
    let dir = tempfile::tempdir().unwrap();
    let (store, keys) = assets(dir.path());
    let mut s = Scene::new(1, "test".into());
    s.background = [10, 20, 30];
    let mut list = show(&keys);
    list.end = End::Hide;
    s.add(Input::Slideshow { show: list.clone() }).unwrap();
    s.add(Input::Image {
        digest: keys[0].clone(),
        stretch: false,
    })
    .unwrap();
    s.layers[1].landscape.visible = false;
    s.layers[1].portrait.visible = false;
    s.layers[1].masks.push(Rect::FULL);
    s.layers[0].portrait.effects.rotation = Rotation::Right;
    let pictures = store.load(&s).unwrap();
    for canvas in [Canvas::Landscape, Canvas::Portrait] {
        let mut c = Compositor::with_pictures(&s, canvas, true, &pictures).unwrap();
        let [w, h] = c.size();
        let mut pixels = vec![0; w * h * 4];
        let mut first = None;
        for t in [0, 24000, 60000, 108000, 24000, 0] {
            c.render(t, &mut pixels);
            let p = pixels.as_chunks::<4>().0;
            let center = p[h / 2 * w + w / 2];
            match t {
                0 => {
                    assert_eq!(center, [0, 0, 0, 255]);
                    if let Some(original) = &first {
                        assert!(original == &pixels);
                    } else {
                        first = Some(pixels.clone());
                    }
                }
                24000 => {
                    assert_eq!(center, [0, 255, 0, 255]);
                    let view = c.mask_view(1).unwrap();
                    assert_eq!(view.source, [20, 80]);
                    let edge = if canvas == Canvas::Landscape {
                        p[h / 2 * w]
                    } else {
                        p[w / 2]
                    };
                    assert_eq!(edge, [10, 20, 30, 255]);
                }
                60000 => assert_eq!(center, [5, 10, 135, 255]),
                _ => {
                    assert!(p.iter().all(|px| *px == [10, 20, 30, 255]));
                    assert!(c.mask_view(1).is_none());
                }
            }
        }
        let a = list.initial().change(&list, 48000, Action::Pause).unwrap();
        c.set_slideshow(1, a);
        c.render(150000, &mut pixels);
        assert_eq!(c.mask_view(1).unwrap().source, [20, 80]);
        c.render_scene(
            150000,
            Clock::Inspect(0),
            &mut pixels,
            &Frames::new(),
            |_| unreachable!(),
        );
        assert_eq!(c.mask_view(1).unwrap().source, [80, 20]);
    }
}

#[test]
fn slideshow_scene_and_room_packages_keep_every_page_once_even_when_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let (store, mut keys) = assets(dir.path());
    keys.push(keys[0].clone());
    let mut s = Scene::new(1, "test".into());
    s.add(Input::Slideshow { show: show(&keys) }).unwrap();
    let bundle = dir.path().join("example.orange-scene");
    store.export_scene(&s, &bundle).unwrap();
    let peer = ImageStore::new(&dir.path().join("peer"));
    let restored = peer.import_scene(&bundle).unwrap();
    assert_eq!(restored, s);
    peer.load(&restored).unwrap();
    let layer = &mut s.layers[0];
    layer.landscape.visible = false;
    layer.portrait.visible = false;
    let mut deck = Deck::default();
    deck.scenes[0] = s;
    let mut data = Vec::new();
    store.write_deck_assets(&deck, &mut data).unwrap();
    let expected: usize = keys[..3]
        .iter()
        .map(|k| {
            std::fs::metadata(dir.path().join("scene-images").join(k))
                .unwrap()
                .len() as usize
                + 4
        })
        .sum();
    assert_eq!(data.len(), expected);
    let third = ImageStore::new(&dir.path().join("third"));
    assert!(
        third
            .read_deck_assets(&deck, &data[..data.len() - 1])
            .is_err()
    );
    assert!(!dir.path().join("third/scene-images").exists());
    third.read_deck_assets(&deck, &data[..]).unwrap();
    let mut visible = deck.scenes[0].clone();
    visible.layers[0].portrait.visible = true;
    third.load(&visible).unwrap();
    std::fs::write(dir.path().join("scene-images").join(&keys[1]), b"invalid").unwrap();
    assert!(store.load(&visible).is_err());
    assert!(store.write_deck_assets(&deck, &mut Vec::new()).is_err());
}

#[test]
fn slideshow_layout_strips_identities_and_rebinds_reused_or_omitted_images_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Scene::new(2, "Original".into());
    let mut list = sample();
    list.slides[2].digest = list.slides[0].digest.clone();
    list.start_paused = true;
    list.end = End::Hide;
    list.stretch = true;
    s.add(Input::Slideshow { show: list.clone() }).unwrap();
    s.add(Input::Image {
        digest: list.slides[1].digest.clone(),
        stretch: false,
    })
    .unwrap();
    let b = Blueprint::from_scenes(&[s]).unwrap();
    let path = dir.path().join("demo.orange-layout");
    b.save(&path).unwrap();
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(
        !raw.contains("digest")
            && !raw.contains("Original")
            && !raw.contains(&list.slides[0].digest)
    );
    let read = Blueprint::open(&path).unwrap();
    assert_eq!(read.roles(), [Role::Image, Role::Image]);
    let page = &read.pages()[0];
    let values = [Some(Binding::Image("f".repeat(64))), Some(Binding::Omit)];
    let result = page.instantiate("Local".into(), &values).unwrap();
    assert_eq!(result.layers.len(), 1);
    let selected = result.layers[0].slideshow().unwrap();
    assert!(selected.start_paused && selected.end == End::Hide && selected.stretch);
    assert_eq!(selected.slides.len(), 2);
    assert_eq!(selected.duration_ms(), 1500);
    assert!(selected.slides.iter().all(|s| s.digest == "f".repeat(64)));
}

use super::*;
use std::time::{Duration, Instant};

fn sample() -> Draft {
    Draft::new(
        Blueprint::parse(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/templates/StudioSet.orange-layout"
        )))
        .unwrap(),
        30,
    )
}

#[test]
fn disabled_pages_and_omitted_videos_never_import_unused_files() {
    let mut d = sample();
    assert_eq!(d.slots()[0].len(), 3);
    d.values[2] = Some(Binding::Omit);
    assert!(d.slots()[3].is_empty());
    d.scenes[1].enabled = false;
    d.paths[2] = Some("unselected.mp4".into());
    d.paths[3] = Some("unselected.srt".into());
    d.values[0] = Some(Binding::Text("Studio".into()));
    d.values[5] = Some(Binding::Text("End".into()));
    d.values[1] = Some(Binding::Omit);
    assert_eq!(d.check(2), Ok(2));
    assert!(d.check(1).is_err());
    assert_eq!(d.slots()[0].len(), 2);
    assert!(d.files().is_empty());
    let mut deck = Deck::default();
    let mut p = Panel {
        draft: Some(d),
        ..Default::default()
    };
    assert!(p.confirm(
        &Default::default(),
        &mut deck,
        Err("unexpected file access")
    ));
    assert_eq!(deck.scenes.len(), 4);
    assert_eq!(deck.current().countdowns().next().unwrap().1, 60);
    assert!(deck.current().bindings().is_empty());
}

fn poll(p: &mut Panel, deck: &mut Deck) -> bool {
    let until = Instant::now() + Duration::from_secs(8);
    while p.pending.is_some() {
        let added = p.poll(deck);
        if added {
            return true;
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn local_files_are_copied_only_on_confirmation_and_one_assignment_fills_all_views() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("private-logo.png");
    image::RgbaImage::from_pixel(36, 18, image::Rgba([57, 100, 122, 255]))
        .save(&path)
        .unwrap();
    let store = ImageStore::new(&root.join("local"));
    let mut d = sample();
    d.values[0] = Some(Binding::Text("Show".into()));
    d.values[5] = Some(Binding::Text("Thanks".into()));
    d.values[2] = Some(Binding::Omit);
    d.values[4] = Some(Binding::Omit);
    let mut p = Panel {
        draft: Some(d),
        ..Default::default()
    };
    let mut deck = Deck::default();
    let before = deck.clone();
    let ctx = egui::Context::default();
    let missing = root.join("missing.png");
    p.task(&ctx, move || Ok(Some(Done::Picked(1, missing))));
    assert!(!poll(&mut p, &mut deck));
    assert!(p.draft.as_ref().unwrap().check(3).is_ok());
    assert_eq!(deck, before);
    assert!(!p.confirm(&ctx, &mut deck, Ok(store.clone())));
    assert!(!poll(&mut p, &mut deck));
    assert_eq!(deck, before);
    assert!(p.draft.is_some() && !p.status.is_empty());
    p.task(&ctx, move || Ok(Some(Done::Picked(1, path))));
    assert!(!poll(&mut p, &mut deck));
    assert!(!root.join("local").exists());
    assert!(!p.confirm(&ctx, &mut deck, Ok(store.clone())));
    assert!(poll(&mut p, &mut deck));
    assert_eq!(deck.scenes.len(), 5);
    let mut identities = std::collections::BTreeSet::new();
    for scene in &deck.scenes[2..] {
        let pictures = store.load(scene).unwrap();
        assert!(scene.host().is_none());
        assert!(scene.media_files().is_empty());
        for l in &scene.layers {
            if let Input::Image { digest, .. } = &l.input {
                identities.insert(digest.clone());
            }
        }
        #[cfg(any(windows, target_os = "macos"))]
        for canvas in [Canvas::Landscape, Canvas::Portrait] {
            let mut c =
                orange_program::scene::Compositor::with_pictures(scene, canvas, true, &pictures)
                    .unwrap();
            let [w, h] = c.size();
            let mut pixels = vec![0; w * h * 4];
            c.render(48000, &mut pixels);
            assert!(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[..3] == [57, 100, 122])
            );
        }
    }
    assert_eq!(identities.len(), 1);
    assert!(
        !serde_json::to_string(&deck)
            .unwrap()
            .contains("private-logo")
    );
}

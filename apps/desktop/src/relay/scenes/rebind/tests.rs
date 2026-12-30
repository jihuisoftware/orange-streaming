use super::super::{Editor, board::tests::press};
use super::*;
use orange_program::scene::{ImageStore, capture::Kind};

#[cfg(windows)]
mod window;

fn camera() -> Target {
    Target::Camera {
        group: "private-group".into(),
        stream: "private-feed".into(),
        max_width: 1280,
        fps: 25,
    }
}

fn input(source: Kind, target: Option<Target>) -> Input {
    Input::Capture {
        source,
        target,
        stretch: false,
        standby_on_loss: false,
    }
}

fn sample(target: Target) -> Deck {
    let mut deck = Deck::default();
    for id in 1..=3 {
        let mut scene = Scene::new(id, format!("test-{id}"));
        scene
            .add(input(target.kind(), (id == 1).then(|| target.clone())))
            .unwrap();
        if id == 1 {
            scene.layers[0].masks.push(Rect {
                x: 0,
                y: 0,
                w: 200,
                h: 200,
            });
            if let Input::Capture {
                standby_on_loss, ..
            } = &mut scene.layers[0].input
            {
                *standby_on_loss = true;
            }
        } else {
            scene.layers[0].video_delay_ms = 100;
            scene.layers[0].portrait.visible = false;
            scene.layers[0].landscape.bounds.x = 200;
            scene.layers[0].landscape.bounds.w = 800;
        }
        if id == 3 {
            deck.append(scene).unwrap();
        } else {
            deck.scenes[id as usize - 1] = scene;
        }
    }
    deck.selected = 1;
    deck.validate().unwrap();
    deck
}

fn donor(deck: &Deck) -> Source {
    Source {
        layer: 1,
        target: camera(),
        instance: Some(7),
        size: [1280, 720],
        masks: deck.current().layers[0].masks.clone(),
        protect: true,
        lock: true,
    }
}

#[test]
fn capture_bindings_keep_destinations_private_and_preserve_local_geometry() {
    let mut deck = sample(camera());
    deck.scenes[0].layers[0].capture_size = Some([1280, 720]);
    let src = donor(&deck);
    let existing = Rect {
        x: 20,
        y: 70,
        w: 100,
        h: 70,
    };
    deck.scenes[1].layers[0].masks.push(existing);
    let result = src.apply(&deck, &BTreeSet::from([(2, 1), (3, 1)])).unwrap();
    assert!(deck.scenes[1].bindings().is_empty());
    assert_eq!(result.current(), deck.current());
    for (now, old) in result.scenes.iter().zip(&deck.scenes).skip(1) {
        let layer = &now.layers[0];
        assert_eq!(now.bindings()[&1], camera());
        assert_eq!(layer.capture_size, Some([1280, 720]));
        assert!(now.guards_capture() && layer.masks.contains(&src.masks[0]));
        assert_eq!(layer.video_delay_ms, 100);
        assert_eq!(
            (layer.landscape, layer.portrait),
            (old.layers[0].landscape, old.layers[0].portrait)
        );
        assert!(!details(now, layer).contains("private-"));
    }
    assert!(result.scenes[1].layers[0].masks.contains(&existing));
    let bytes = serde_json::to_string(&result).unwrap();
    assert!(!bytes.contains("private-") && !bytes.contains("target"));
    let reopened: Deck = serde_json::from_str(&bytes).unwrap();
    assert!(
        reopened
            .scenes
            .iter()
            .all(|s| s.bindings().is_empty() && s.guards_capture())
    );
}

#[test]
fn capture_bindings_reject_the_entire_selection_on_any_ineligible_row() {
    let deck = sample(camera());
    let src = donor(&deck);
    for mode in 0..7 {
        let mut changed = deck.clone();
        let l = &mut changed.scenes[2].layers[0];
        match mode {
            0 => l.locked = true,
            1 => l.landscape.visible = false,
            2 => l.input = input(Kind::Display, None),
            3 => l.input = input(Kind::Camera, Some(camera())),
            4 => l.capture_size = Some([640, 360]),
            5 => {
                l.masks = (1..=8)
                    .map(|x| Rect {
                        x,
                        y: 0,
                        w: 70,
                        h: 100,
                    })
                    .collect()
            }
            _ => l.input = Input::Solid { rgb: [0; 3] },
        }
        assert!(
            src.apply(&changed, &BTreeSet::from([(2, 1), (3, 1)]))
                .is_err()
        );
        assert!(changed.scenes[1].bindings().is_empty());
    }
    for keys in [
        BTreeSet::new(),
        BTreeSet::from([(1, 1)]),
        BTreeSet::from([(2, 1), (3, 99)]),
    ] {
        assert!(src.apply(&deck, &keys).is_err());
    }
}

#[test]
fn capture_bindings_locate_an_empty_slot_without_choosing_a_device() {
    let mut deck = sample(camera());
    deck.scenes[0].layers[0].input = input(Kind::Camera, None);
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(dir.path()))).independent();
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    press(&mut editor, &ctx, "采集绑定清单…");
    assert!(editor.pending() && editor.ready().is_none());
    assert!(editor.bindings.as_ref().unwrap().source.is_none());
    press(&mut editor, &ctx, "定位 3-1");
    assert_eq!((editor.deck.selected, editor.layer), (3, Some(1)));
    assert!(!editor.pending() && editor.ready().is_none());
    assert!(
        editor
            .saved_scenes()
            .iter()
            .all(|s| s.bindings().is_empty())
    );
}

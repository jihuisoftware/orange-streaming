use super::super::tests::Desk;
use super::*;
use egui::{Event, Modifiers};
use orange_program::scene::{
    Deck, Input,
    motion::{Key, Track},
};

fn layout() -> Deck {
    let mut deck = Deck::default();
    let mut scene = Scene::new(2, "Card set".into());
    for (x, y, w) in [
        (100, 100, 100),
        (260, 200, 120),
        (700, 300, 100),
        (20, 800, 200),
    ] {
        scene.add(Input::Solid { rgb: [12, 206, 34] }).unwrap();
        let l = scene.layers.last_mut().unwrap();
        l.landscape.bounds = Rect { x, y, w, h: 100 };
        l.portrait.bounds = Rect {
            x: y,
            y: x,
            w: 100,
            h: w,
        };
        l.locked = y == 800;
    }
    deck.scenes[1] = scene;
    deck.selected = 2;
    deck.validate().unwrap();
    deck
}

fn positions(deck: &Deck) -> Vec<Rect> {
    deck.current()
        .layers
        .iter()
        .map(|l| l.landscape.bounds)
        .collect()
}

#[test]
fn group_drag_and_distribution_commit_once_and_undo_together() {
    let dir = tempfile::tempdir().unwrap();
    let before = layout();
    let mut ui = Desk::with_deck(dir.path(), before.clone());
    ui.click("多选排版");
    ui.click("全选可排版图层");
    ui.click("靠上");
    ui.click("水平等距");
    let area = ui.area();
    let point = |x, y| area.min + egui::vec2(area.width() * x, area.height() * y);
    let start = point(0.15, 0.15);
    let end = point(0.25, 0.35);
    ui.button(start, true);
    ui.draw(vec![Event::PointerMoved(end)]);
    ui.button(end, false);
    ui.draw(vec![]);
    assert!(ui.saves.is_empty() && ui.editor.pending() && ui.editor.ready().is_none());
    assert_eq!(ui.editor.saved, before);
    ui.click("应用排版");
    assert_eq!(ui.saves.len(), 1);
    let after = ui.saves[0].clone();
    let b = positions(&after);
    assert_eq!([b[0].x, b[1].x, b[2].x], [200, 490, 800]);
    for (i, rect) in b.iter().take(3).enumerate() {
        assert_eq!(rect.y, 300);
        assert_eq!(
            after.current().layers[i].portrait,
            before.current().layers[i].portrait
        );
    }
    assert_eq!(after.current().layers[3], before.current().layers[3]);
    ui.click("撤销");
    assert_eq!(ui.saves[1], before);
    ui.click("重做");
    assert_eq!(ui.saves[2], after);
}

#[test]
fn staged_resize_keeps_shared_edges_and_rejects_every_subminimum_box() {
    let layers = [
        Member {
            id: 3,
            bounds: Rect {
                x: 0,
                y: 30,
                w: 500,
                h: 400,
            },
        },
        Member {
            id: 7,
            bounds: Rect {
                x: 500,
                y: 30,
                w: 500,
                h: 400,
            },
        },
    ];
    for width in 10..=900 {
        let dest = Rect {
            x: 60,
            y: 55,
            w: width,
            h: 115,
        };
        let result = transform(&layers, dest);
        if width < 20 {
            assert!(result.is_err());
            continue;
        }
        let result = result.unwrap();
        assert_eq!(envelope(&result), Some(dest));
        assert_eq!(result[0].bounds.x + result[0].bounds.w, result[1].bounds.x);
        assert_eq!(result[0].id, 3);
        assert_eq!(result[1].id, 7);
    }
}

#[test]
fn spacing_is_deterministic_for_unequal_sizes_and_refuses_overlap_without_a_partial_move() {
    let mut v =
        [(7, 350, 225), (5, 31, 91), (3, 794, 99), (11, 669, 51)].map(|(id, y, h)| Member {
            id,
            bounds: Rect { x: 50, y, w: 10, h },
        });
    let original = envelope(&v);
    Axis::Y.distribute(&mut v).unwrap();
    assert_eq!(envelope(&v), original);
    assert_eq!(v.map(|v| v.id), [7, 5, 3, 11]);
    let gaps = [(1, 0), (0, 3), (3, 2)].map(|(a, b)| v[b].bounds.y - v[a].bounds.y - v[a].bounds.h);
    assert!(gaps.iter().max().unwrap() - gaps.iter().min().unwrap() <= 1);
    let unchanged = v;
    assert!(Axis::X.distribute(&mut v).is_err());
    assert_eq!(v, unchanged);
}

#[test]
fn common_keyframe_edits_leave_starts_other_keys_and_ineligible_layers_alone() {
    let mut deck = layout();
    let s = &mut deck.scenes[1];
    for (i, l) in s.layers.iter_mut().enumerate() {
        let bounds = l.landscape.bounds;
        l.motion.landscape = Some(Box::new(Track {
            start_opacity: 100,
            repeat: Default::default(),
            keys: vec![
                Key {
                    at_ms: if i == 2 { 600 } else { 400 },
                    bounds: Rect {
                        x: bounds.x + 10,
                        ..bounds
                    },
                    opacity: 90,
                    interpolation: Default::default(),
                },
                Key {
                    at_ms: 1000,
                    bounds,
                    opacity: 100,
                    interpolation: Default::default(),
                },
            ],
        }));
    }
    s.validate().unwrap();
    let mut group = Group::new(s, Canvas::Landscape, Clock::Inspect(400 * 48), None);
    group.ids = s
        .layers
        .iter()
        .filter(|l| eligible(l, group.canvas, &group.timeline))
        .map(|l| l.id)
        .collect();
    assert_eq!(group.ids.len(), 2);
    let mut items = group.positions();
    Axis::Y.align(&mut items, Edge::End);
    assert!(group.write(&items));
    let mut expected = s.clone();
    expected.layers[0]
        .motion
        .landscape
        .as_deref_mut()
        .unwrap()
        .keys[0]
        .bounds
        .y = 200;
    assert_eq!(group.view(), &expected);
    assert!(!group.matches(s, Canvas::Portrait));
    s.layers[0].locked = true;
    assert!(!group.matches(s, Canvas::Landscape));
}

#[test]
fn hidden_transparent_locked_and_music_layers_cannot_enter_the_selection() {
    use orange_program::scene::media::{Clip, Format, MediaFile};
    let mut deck = layout();
    let s = &mut deck.scenes[1];
    s.layers[0].landscape.visible = false;
    s.layers[1].landscape.opacity = 0;
    s.add(Input::Media {
        clip: Clip::new(MediaFile {
            format: Format::Wav,
            digest: "bb".repeat(32),
        }),
    })
    .unwrap();
    let group = Group::new(s, Canvas::Landscape, Clock::Running(48000), Some(1));
    assert!(group.ids.is_empty());
    assert_eq!(
        s.layers
            .iter()
            .filter(|l| eligible(l, group.canvas, &group.timeline))
            .map(|l| l.id)
            .collect::<Vec<_>>(),
        [3]
    );
}

#[test]
fn escape_during_a_drag_rolls_back_only_the_last_gesture() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = Desk::with_deck(dir.path(), layout());
    ui.click("多选排版");
    ui.click("全选可排版图层");
    ui.click("靠左");
    let aligned = ui.editor.arrange.as_ref().unwrap().draft.clone();
    let area = ui.area();
    let start = area.min + area.size() * 0.15;
    let end = start + area.size() * 0.2;
    ui.button(start, true);
    ui.draw(vec![Event::PointerMoved(end)]);
    assert_ne!(ui.editor.arrange.as_ref().unwrap().draft, aligned);
    ui.draw(vec![Event::Key {
        key: egui::Key::Escape,
        pressed: true,
        repeat: false,
        physical_key: None,
        modifiers: Modifiers::NONE,
    }]);
    ui.button(end, false);
    assert_eq!(ui.editor.arrange.as_ref().unwrap().draft, aligned);
    assert!(ui.saves.is_empty());
    ui.click("取消排版");
    assert_eq!(ui.editor.saved, layout());
}

#[test]
fn cancel_and_reset_leave_the_saved_scene_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = Desk::with_deck(dir.path(), layout());
    ui.click("多选排版");
    ui.click("全选可排版图层");
    ui.click("靠左");
    ui.click("重置排版");
    assert_eq!(
        ui.editor.arrange.as_ref().unwrap().draft,
        layout().scenes[1]
    );
    ui.click("靠下");
    ui.draw(vec![Event::Key {
        key: egui::Key::Escape,
        pressed: true,
        repeat: false,
        physical_key: None,
        modifiers: Modifiers::NONE,
    }]);
    assert!(ui.saves.is_empty() && !ui.editor.pending());
    assert_eq!(ui.editor.saved, layout());
}

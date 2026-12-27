use super::*;

#[test]
fn layer_reuse_descriptions_leave_local_capture_identifiers_private() {
    let mut s = super::super::Scene::new(1, "Test".into());
    s.add(Input::Capture {
        source: orange_program::scene::capture::Kind::Display,
        target: Some(orange_program::scene::capture::Target::Display {
            handle: 12345,
            device: "private-device".into(),
        }),
        standby_on_loss: true,
        stretch: false,
    })
    .unwrap();
    let info = detail(&s.layers[0]);
    assert!(info.contains("中断保护"));
    assert!(!info.contains("private-device") && !info.contains("12345"));
}

use crate::relay::scenes::PlacementDesk;
use orange_program::scene::{
    Rect,
    capture::{Kind, Target},
};

fn from_other(desk: &mut PlacementDesk) {
    for label in ["复用图层", "画中画 · #2", "全屏测试 · #1"] {
        desk.click(label);
    }
}

#[test]
fn layer_reuse_confirms_ordered_group_once_and_keeps_the_original() {
    let temp = tempfile::tempdir().unwrap();
    let mut deck = Deck::default();
    deck.selected = 2;
    let src = &mut deck.scenes[0];
    src.add(Input::Solid { rgb: [20, 165, 30] }).unwrap();
    src.add(Input::Solid { rgb: [94, 12, 105] }).unwrap();
    src.layers[1].landscape.bounds = Rect {
        x: 300,
        y: 0,
        w: 500,
        h: 600,
    };
    src.layers[2].portrait.visible = false;
    src.layers[2].overlay = true;
    src.layers.swap(1, 2);
    let mut desk = PlacementDesk::with_deck(temp.path(), deck.clone());
    from_other(&mut desk);
    assert!(desk.editor.pending() && desk.editor.ready().is_none());
    assert!(desk.editor.preview_saved(&deck.scenes[0]).is_err());
    desk.click("全选图层");
    desk.click("清空图层选择");
    desk.click("色块 #2");
    desk.click("取消复用图层");
    assert_eq!(desk.editor.ready().unwrap(), deck.current());
    assert!(desk.saves.is_empty());
    from_other(&mut desk);
    for label in ["色块 #2", "色块 #3"] {
        desk.click(label);
    }
    assert!(desk.saves.is_empty());
    desk.click("加入当前草稿");
    assert_eq!(desk.saves.len(), 1);
    assert!(!desk.editor.pending());
    let saved = desk.saves[0].clone();
    assert_eq!(saved.scenes[0], deck.scenes[0]);
    let target = saved.current();
    assert_eq!(target.layers.len(), 3);
    assert_eq!(target.layers[1].input, deck.scenes[0].layers[1].input);
    assert!(target.layers[1].overlay && !target.layers[1].portrait.visible);
    assert_eq!(
        target.layers[2].landscape,
        deck.scenes[0].layers[2].landscape
    );
    assert_eq!(desk.editor.layer, Some(3));
    desk.click("撤销");
    assert_eq!(desk.editor.deck, deck);
    desk.click("重做");
    assert_eq!(desk.editor.deck, saved);
    desk.click("复用图层");
    desk.click("加入当前草稿");
    let layers = &desk.editor.ready().unwrap().layers;
    assert_eq!(layers[3].id, 4);
    assert_eq!(layers[3].input, layers[2].input);
    desk.click("显示");
    let layers = &desk.editor.ready().unwrap().layers;
    assert!(!layers[3].landscape.visible && layers[2].landscape.visible);
    assert_eq!(desk.editor.deck.scenes[0], deck.scenes[0]);
}

#[test]
fn layer_reuse_explicit_hidden_device_never_returns_after_revocation() {
    let temp = tempfile::tempdir().unwrap();
    let mut deck = Deck::default();
    deck.selected = 2;
    let src = &mut deck.scenes[0];
    src.add(Input::Capture {
        source: Kind::Window,
        target: Some(Target::Window {
            handle: 12345,
            process: 1,
            thread: 4,
            class: "test-private".into(),
        }),
        stretch: true,
        standby_on_loss: true,
    })
    .unwrap();
    // No device is opened in this test.
    src.layers[1].landscape.visible = false;
    src.layers[1].portrait.visible = false;
    let mut desk = PlacementDesk::with_deck(temp.path(), deck);
    let bound = |desk: &PlacementDesk| {
        matches!(
            &desk.editor.deck.current().layers.last().unwrap().input,
            Input::Capture {
                target: Some(_),
                ..
            }
        )
    };
    from_other(&mut desk);
    desk.click("窗口 #2");
    desk.click("加入当前草稿");
    assert!(!bound(&desk));
    desk.click("撤销");
    from_other(&mut desk);
    desk.click("窗口 #2");
    desk.click("沿用本机绑定");
    desk.click("加入当前草稿");
    assert!(bound(&desk));
    desk.click("撤销");
    desk.click("重做");
    assert!(!bound(&desk));
    from_other(&mut desk);
    desk.click("窗口 #2");
    desk.click("沿用本机绑定");
    desk.click("解除全部预览绑定");
    assert!(desk.editor.reuse.is_none());
    for saved in std::iter::once(&desk.editor.deck)
        .chain(desk.editor.undo.iter())
        .chain(desk.editor.redo.iter())
    {
        assert!(
            saved
                .scenes
                .iter()
                .flat_map(|s| &s.layers)
                .all(|l| !matches!(
                    &l.input,
                    Input::Capture {
                        target: Some(_),
                        ..
                    }
                ))
        );
    }
}

//! The fixture owns its own non-activating colour window.
use super::*;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tools/test-support/capture-window.rs"
));

fn draw(editor: &mut Editor, ctx: &egui::Context) {
    let _ = ctx.run(
        egui::RawInput {
            focused: true,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1350., 970.),
            )),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| editor.edit(ui, |_| Ok(())));
        },
    );
}

fn wait(editor: &mut Editor, ctx: &egui::Context, check: impl Fn(&Editor) -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        draw(editor, ctx);
        if check(editor) {
            return;
        }
        assert!(
            Instant::now() < end,
            "capture review did not reach requested state"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
#[ignore = "dedicated Windows test window and live scene controls"]
fn capture_bindings_review_resize_commit_and_revoke_in_the_editor() {
    let window = TestWindow::open();
    let dir = tempfile::tempdir().unwrap();
    let deck = sample(window.target());
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(dir.path()))).independent();
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    wait(&mut editor, &ctx, |e| e.ready().is_some());
    let original = editor.capture.frames.frames[&1].dimensions();
    let click = |e: &mut Editor, label: &str| press(e, &ctx, label);
    click(
        &mut editor,
        &format!("锁定采集尺寸 {} × {}", original.0, original.1),
    );
    assert_eq!(
        editor.deck.current().layers[0].capture_size,
        Some([original.0, original.1])
    );
    let review = |e: &mut Editor| {
        for label in ["采集绑定清单…", "绑定 2-1", "绑定 3-1", "核对跨场景绑定…"]
        {
            click(e, label);
        }
        assert!(e.pending() && e.ready().is_none());
        assert!(e.deck.scenes[1].bindings().is_empty());
        assert!(e.bindings.as_ref().unwrap().review);
    };
    review(&mut editor);
    window.change(1);
    wait(&mut editor, &ctx, |e| {
        e.bindings.as_ref().is_some_and(|p| p.expired)
    });
    assert!(editor.deck.scenes[2].bindings().is_empty());
    click(&mut editor, "关闭绑定清单");
    window.change(4);
    wait(&mut editor, &ctx, |e| e.ready().is_some());
    review(&mut editor);
    click(&mut editor, "返回绑定选择");
    click(&mut editor, "核对跨场景绑定…");
    click(&mut editor, "确认绑定所选图层");
    assert_eq!(editor.deck.selected, 1);
    for scene in editor.saved_layouts() {
        assert_eq!(scene.bindings()[&1], window.target());
        assert_eq!(scene.layers[0].capture_size, Some([original.0, original.1]));
        assert_eq!(scene.layers[0].masks.len(), 1);
        assert!(scene.guards_capture());
    }
    let bytes = serde_json::to_string(&editor.saved).unwrap();
    assert!(!bytes.contains(CLASS) && !bytes.contains("target"));
    click(&mut editor, "撤销");
    assert!(
        editor
            .deck
            .scenes
            .iter()
            .skip(1)
            .all(|s| s.bindings().is_empty() && !s.guards_capture())
    );
    click(&mut editor, "重做");
    assert!(
        editor
            .deck
            .scenes
            .iter()
            .skip(1)
            .all(|s| s.bindings().is_empty() && s.guards_capture())
    );
    review(&mut editor);
    click(&mut editor, "确认绑定所选图层");
    click(&mut editor, "采集绑定清单…");
    click(&mut editor, "定位 2-1");
    assert!(editor.capture.frames.frames.is_empty() && editor.ready().is_none());
    wait(&mut editor, &ctx, |e| e.ready().is_some());
    assert_eq!(editor.capture.frames.frames[&1].dimensions(), original);
    click(&mut editor, "解除全部预览绑定");
    assert!(
        editor
            .saved_layouts()
            .iter()
            .all(|s| s.bindings().is_empty())
    );
    assert!(
        editor
            .undo
            .iter()
            .chain(&editor.redo)
            .flat_map(|d| &d.scenes)
            .all(|s| s.bindings().is_empty())
    );
    eprintln!(
        "Capture binding evidence {}",
        serde_json::json!({"width":original.0,"height":original.1,"scenes":3,"destinations":2,"stale_resize_rejected":true,"mask_preserved":true,"size_preserved":true,"revocation_checked":true,"local_only":true})
    );
}

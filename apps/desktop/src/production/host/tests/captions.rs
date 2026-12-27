use super::*;
use orange_program::{
    captions::{Alignment, Style, Theme},
    rundown::{Kind, Segment},
};

#[test]
fn caption_layout_editor_keeps_rehearsal_local_and_freezes_both_canvases() {
    let dir = tempfile::tempdir().unwrap();
    let (editor, _) = fixture(dir.path());
    let path = dir.path().join("presenter.json");
    let mut plan = Plan::default();
    plan.sheet.items.push(Segment {
        gestures: Vec::new(),
        title: "杯子".into(),
        text: "今天介绍这款随行水杯。".into(),
        kind: Kind::Product,
    });
    plan.save(&path).unwrap();
    let before = fs::read(&path).unwrap();
    let mut draft = Draft::open(dir.path());
    draft.enabled = true;
    draft.visible = true;
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click = |d: &mut Draft, label: &str| catalogue::click(&ctx, d, &editor, label);
    for name in ["字幕排版与预览", "当前段落", "下方卡片", "竖屏字幕"] {
        click(&mut draft, name);
    }
    assert_eq!(fs::read(&path).unwrap(), before);
    click(&mut draft, "留出右下角");
    click(&mut draft, "深底黄字");
    click(&mut draft, "显示商品标题");
    let saved = Plan::load(&path).unwrap();
    let narrow = saved.sheet.caption_layout.portrait;
    assert_eq!(narrow.lines, 2);
    assert_eq!(narrow.theme, Theme::Yellow);
    assert_eq!(narrow.alignment, Alignment::Left);
    assert_eq!(narrow.right, 24);
    assert!(!narrow.show_title);
    assert_eq!(saved.sheet.caption_layout.landscape, Style::default());
    let frozen = draft.freeze(&editor, None).unwrap().unwrap();
    let read: Rundown = serde_json::from_value(frozen["rundown"].clone()).unwrap();
    assert_eq!(read.caption_layout, saved.sheet.caption_layout);
    click(&mut draft, "复制到横屏字幕");
    let copied = Plan::load(&path).unwrap();
    assert_eq!(copied.sheet.caption_layout.landscape, narrow);
    click(&mut draft, "恢复本画幅默认字幕");
    let opened = Draft::open(dir.path());
    assert_eq!(opened.plan.sheet.caption_layout.landscape, narrow);
    assert_eq!(opened.plan.sheet.caption_layout.portrait, Style::default());
    assert_ne!(opened.plan.sheet.caption_layout, read.caption_layout);
    assert_eq!(opened.plan.sheet.items, plan.sheet.items);
    assert!(!opened.enabled);
    let raw = fs::read_to_string(&path).unwrap();
    assert!(!raw.contains("新来的朋友") && !raw.contains("随行水杯，稍后"));
}

#[cfg(windows)]
#[test]
fn caption_layout_survives_a_classic_room_save_and_rejects_an_invalid_edit() {
    let mut store =
        crate::room::RoomStore::initialize(rusqlite::Connection::open_in_memory().unwrap())
            .unwrap();
    let mut room = store.load().unwrap();
    room.rundown.show_captions = true;
    room.rundown.caption_layout.landscape = Style {
        size: 54,
        lines: 2,
        alignment: Alignment::Right,
        theme: Theme::Paper,
        ..Default::default()
    };
    store.save(&mut room).unwrap();
    let saved = room.rundown.clone();
    room.rundown.caption_layout.portrait.left = 90;
    assert!(store.save(&mut room).is_err());
    assert_eq!(store.load().unwrap().rundown, saved);
}

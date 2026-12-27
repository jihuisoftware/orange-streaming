use super::*;
use orange_program::gesture::Action;

#[test]
fn script_gestures_edit_save_reorder_and_keep_the_frozen_version() {
    let dir = tempfile::tempdir().unwrap();
    let (editor, _) = fixture(dir.path());
    let path = dir.path().join("presenter.json");
    let mut draft = Draft::open(dir.path());
    draft.enabled = true;
    draft.visible = true;
    draft.plan.opening = "开场".into();
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click = |d: &mut Draft, label: &str| catalogue::click(&ctx, d, &editor, label);
    for label in [
        "使用示例节目",
        "开场词形象动作",
        "添加眨眼",
        "开场词形象动作",
        "本段形象动作",
        "添加问候",
        "添加结束点",
        "下移",
    ] {
        click(&mut draft, label);
    }
    let saved = Plan::load(&path).unwrap();
    assert_eq!(saved.sheet.opening_gestures[0].action, Action::Blink);
    assert!(saved.sheet.items[0].gestures.is_empty());
    let marks = &saved.sheet.items[1].gestures;
    assert_eq!(marks.len(), 2);
    assert_eq!((marks[0].at_ms, marks[0].action), (0, Action::Greet));
    assert_eq!((marks[1].at_ms, marks[1].action), (1500, Action::Stop));
    let frozen = draft.freeze(&editor, None).unwrap().unwrap();
    click(&mut draft, "移除本段");
    assert_eq!(Plan::load(&path).unwrap().sheet.items.len(), 2);
    click(&mut draft, "撤销移除");
    let restored = Draft::open(dir.path());
    assert_eq!(restored.plan.sheet, saved.sheet);
    assert_eq!(
        frozen["rundown"]["items"][1]["gestures"][0]["action"],
        "greet"
    );
}

use super::*;
use crate::programme::Editor;
use egui::{Context, Event, RawInput};
use orange_program::materials::{Card, Type};
use std::fs;

impl Editor {
    /// Inject a local path at the native picker boundary.
    pub(crate) fn review_table(&mut self, sheet: &Rundown, source: &Path) {
        self.show_materials = true;
        self.materials.batch.review = Some(load(source, sheet).unwrap());
    }
}

fn sheet() -> Rundown {
    let old = Card {
        code: "CUP".into(),
        kind: Type::Product,
        title: "试播杯".into(),
        facts: "39 元".into(),
        script: "三十九元".into(),
        approved: true,
        ..Default::default()
    };
    let mut s = Rundown::default();
    s.items.push(old.segment().unwrap());
    s.materials.cards.push(old);
    s
}
const CSV: &str = "编号,类型,名称,别名,事实,话术\nCUP,商品,试播杯,水杯,49 元,四十九元\nHELP,知识,配送,,门店自提,欢迎到店自提\n";

fn draw(
    ctx: &Context,
    editor: &mut Editor,
    sheet: &mut Rundown,
    events: Vec<Event>,
) -> (egui::FullOutput, bool) {
    let mut changed = false;
    let output = ctx.run(
        RawInput {
            events,
            focused: true,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(650., 1210.),
            )),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                changed |= editor.edit(ui, sheet, None, &mut |_| panic!("unexpected speech"));
            });
        },
    );
    (output, changed)
}
fn click(ctx: &Context, editor: &mut Editor, sheet: &mut Rundown, title: &str) -> bool {
    draw(ctx, editor, sheet, vec![]);
    let pos = draw(ctx, editor, sheet, vec![])
        .0
        .shapes
        .into_iter()
        .find_map(|s| {
            if let egui::Shape::Text(t) = s.shape
                && t.galley.job.text == title
            {
                let r = t.visual_bounding_rect().intersect(s.clip_rect);
                return r.is_positive().then_some(r.center());
            }
            None
        })
        .unwrap_or_else(|| panic!("missing {title}"));
    let event = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let down = draw(
        ctx,
        editor,
        sheet,
        vec![Event::PointerMoved(pos), event(true)],
    )
    .1;
    draw(ctx, editor, sheet, vec![event(false)]).1 || down
}

#[test]
fn only_the_final_click_changes_the_editor_and_undo_restores_both_lists() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("资料.csv");
    fs::write(&path, CSV).unwrap();
    let mut editor = Editor::default();
    let mut sheet = sheet();
    let original = sheet.clone();
    editor.review_table(&sheet, &path);
    fs::write(&path, b"later version").unwrap();
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    for title in [
        "本条已核对，审核通过",
        "替换第 1 段 · 试播杯",
        "新增 · HELP · 配送 · 忽略",
        "本条已核对，审核通过",
        "将这条话术追加到节目单末尾",
        "检查全部选择",
        "返回核对",
        "检查全部选择",
    ] {
        assert!(!click(&ctx, &mut editor, &mut sheet, title));
        assert_eq!(sheet, original);
    }
    assert!(click(&ctx, &mut editor, &mut sheet, "应用到房间草稿"));
    assert_eq!(sheet.materials.cards.len(), 2);
    assert_eq!(sheet.items.len(), 2);
    assert_eq!(sheet.items[0].text, "四十九元");
    assert_eq!(sheet.items[1].text, "欢迎到店自提");
    assert_eq!(sheet.materials.published().cards.len(), 2);
    assert!(click(&ctx, &mut editor, &mut sheet, "撤销本次更新"));
    assert_eq!(sheet, original);
}

#[test]
fn exporting_never_overwrites_input_and_conflict_review_is_explicit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("original.csv");
    let mut sheet = sheet();
    save_csv(&path, &sheet.materials).unwrap();
    let before = fs::read(&path).unwrap();
    sheet.materials.cards[0].facts = "45 元".into();
    assert!(save_csv(&path, &sheet.materials).is_err());
    assert!(save_csv(&path.with_extension("tmp"), &sheet.materials).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    let mut editor = Editor::default();
    editor.review_table(&sheet, &path);
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let old = sheet.clone();
    for title in [
        "本条已核对，审核通过",
        "检查全部选择",
        "我已核对本条版本冲突",
        "采用为待审核",
        "检查全部选择",
        "取消本次更新",
    ] {
        assert!(!click(&ctx, &mut editor, &mut sheet, title));
        assert_eq!(sheet, old);
    }
    editor.review_table(&sheet, &path);
    for title in ["我已核对本条版本冲突", "采用为待审核", "检查全部选择"] {
        assert!(!click(&ctx, &mut editor, &mut sheet, title));
    }
    assert!(click(&ctx, &mut editor, &mut sheet, "应用到房间草稿"));
    assert!(sheet.materials.published().cards.is_empty());
    assert_eq!(sheet.materials.cards[0].facts, "39 元");
    assert_eq!(sheet.items, old.items);
    sheet.items[0].text = "later".into();
    draw(&ctx, &mut editor, &mut sheet, vec![]);
    assert!(editor.materials.batch.undo.is_none());
}

#[test]
fn all_new_uses_only_drafts_and_stale_previews_close_on_a_programme_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("in.csv");
    fs::write(&path, CSV).unwrap();
    let mut sheet = sheet();
    let old = sheet.clone();
    let mut editor = Editor::default();
    editor.review_table(&sheet, &path);
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    assert!(!click(&ctx, &mut editor, &mut sheet, "全部新增转待审"));
    assert!(!click(&ctx, &mut editor, &mut sheet, "检查全部选择"));
    assert!(click(&ctx, &mut editor, &mut sheet, "应用到房间草稿"));
    assert_eq!(sheet.materials.published(), old.materials);
    assert_eq!(sheet.materials.cards.len(), 2);
    assert_eq!(sheet.items, old.items);
    editor.review_table(&sheet, &path);
    sheet.items.clear();
    draw(&ctx, &mut editor, &mut sheet, vec![]);
    assert!(editor.materials.batch.review.is_none());
}

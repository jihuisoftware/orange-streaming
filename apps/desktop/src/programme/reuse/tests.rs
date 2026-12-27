use super::*;
use serde_json::json;

fn source() -> Script {
    serde_json::from_value(
        json!({"opening":"Opening","opening_gestures":[{"at_ms":0,"action":"blink"}],
        "items":[{"title":"Park","text":"Quote","gestures":[{"at_ms":81,"action":"greet"}]},
                 {"title":"Lake","text":"Finish"}]}),
    )
    .unwrap()
}

fn click(ctx: &egui::Context, text: &str, mut draw: impl FnMut(&mut egui::Ui)) {
    let mut paint = |events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 1800.),
                )),
                focused: true,
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| draw(ui));
            },
        )
    };
    paint(vec![]);
    let pos = paint(vec![])
        .shapes
        .into_iter()
        .find_map(|s| {
            if let egui::Shape::Text(t) = s.shape
                && t.galley.job.text == text
            {
                let r = t.visual_bounding_rect().intersect(s.clip_rect);
                return r.is_positive().then_some(r.center());
            }
            None
        })
        .unwrap_or_else(|| panic!("missing {text}"));
    for pressed in [true, false] {
        paint(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            },
        ]);
    }
}

#[test]
fn programme_versions_cancel_undo_and_expire_on_a_manual_edit() {
    let ctx = egui::Context::default();
    let mut editor = Editor::default();
    let mut sheet = Rundown::default();
    let mut line = String::new();
    let run = |editor: &mut Editor, line: &mut String, sheet: &mut Rundown, text: &str| {
        let mut changed = false;
        click(&ctx, text, |ui| changed |= editor.reuse(ui, line, sheet));
        changed
    };
    editor.review(Review::new("Test".into(), source()));
    assert!(!run(&mut editor, &mut line, &mut sheet, "取消复用"));
    assert!(editor.changes.review.is_none() && sheet.items.is_empty());
    for _ in 0..2 {
        editor.review(Review::new("Test".into(), source()));
        assert!(run(
            &mut editor,
            &mut line,
            &mut sheet,
            "将所选内容应用到草稿"
        ));
        assert!(source().matches(&line, &sheet));
        if sheet.review_answers {
            break;
        }
        sheet.review_answers = true;
        assert!(run(&mut editor, &mut line, &mut sheet, "撤销本次复用"));
        assert!(sheet.items.is_empty() && line.is_empty() && sheet.review_answers);
    }
    sheet.items[0].text = "Operator edit".into();
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default()
            .show(ctx, |ui| assert!(!editor.reuse(ui, &mut line, &mut sheet)));
    });
    assert!(editor.changes.undo.is_none());
    assert_eq!(sheet.items[0].text, "Operator edit");
}

#[cfg(windows)]
#[test]
fn programme_versions_legacy_room_commits_only_once_and_never_changes_title() {
    use crate::room::RoomStore;
    let mut store = RoomStore::initialize(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut room = store.create("Room").unwrap();
    let revision = room.revision;
    let ctx = egui::Context::default();
    let mut editor = Editor::default();
    editor.review(Review::new("Earlier".into(), source()));
    click(&ctx, "选用第 2 段", |ui| {
        editor.show(ui, &mut store, &mut room, false);
    });
    assert_eq!(room.revision, revision);
    click(&ctx, "将所选内容应用到草稿", |ui| {
        editor.show(ui, &mut store, &mut room, false);
    });
    let r = store.select(room.id).unwrap();
    assert_eq!(r.revision, revision + 1);
    assert_eq!(r.title, "Room");
    assert_eq!(r.opening, "Opening");
    assert_eq!(r.rundown.items, [source().items.remove(0)]);
    assert_eq!(r.rundown.opening_gestures, source().opening_gestures);
}

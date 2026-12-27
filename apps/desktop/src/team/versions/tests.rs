use super::*;
use serde_json::json;

fn page() -> Page {
    serde_json::from_value(json!({"room":7,"before":null,"more":false,
    "entries":[{"show":77,"title":"Source","revision":4,"opening":true,"segments":0,
        "starts":10000,"state":"cancelled"}]}))
    .unwrap()
}
fn edition() -> Edition {
    serde_json::from_value(json!({"room":7,"show":77,"revision":4,"script":{
        "opening":"Speech","opening_gestures":[],"items":[]}}))
    .unwrap()
}

#[test]
fn programme_versions_bind_page_room_show_revision_and_counts() {
    let mut panel = Panel::default();
    assert!(!panel.accept(page()));
    panel.list(8, None);
    assert!(!panel.accept(page()));
    panel.list(7, Some(88));
    assert!(!panel.accept(page()));
    panel.list(7, None);
    let mut bad = page();
    bad.entries.push(bad.entries[0].clone());
    assert!(!panel.accept(bad));
    panel.list(7, None);
    assert!(panel.accept(page()));
    for i in 0..4 {
        let mut e = edition();
        match i {
            0 => e.room += 1,
            1 => e.show += 1,
            2 => e.revision -= 1,
            _ => e.script.opening.clear(),
        }
        panel.select(7, 77);
        assert!(panel.review(e).is_none());
    }
    panel.select(7, 77);
    assert_eq!(panel.review(edition()).unwrap().source.opening, "Speech");
    assert!(panel.review(edition()).is_none());
}

#[test]
#[ignore = "run with the isolated PostgreSQL programme version test"]
fn native_panel_reuses_a_frozen_programme() {
    use crate::team::Panel as Desk;
    use std::time::{Duration, Instant};
    let mut desk = Desk {
        base: std::env::var("ORANGE_TEST_TEAM_BASE").unwrap(),
        token: std::env::var("ORANGE_TEST_TEAM_MEMBER").unwrap(),
        ..Default::default()
    };
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let draw = |desk: &mut Desk, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 3000.),
                )),
                focused: true,
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(desk.show(ui, None, None).is_none());
                });
            },
        )
    };
    let wait = |desk: &mut Desk| {
        let until = Instant::now() + Duration::from_secs(12);
        while desk.pending.is_some() {
            draw(desk, vec![]);
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(15));
        }
    };
    let click = |desk: &mut Desk, text: &str| {
        draw(desk, vec![]);
        let pos = draw(desk, vec![])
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
            draw(
                desk,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        wait(desk);
    };
    desk.send(&ctx, Action::Workspace);
    wait(&mut desk);
    let room_id = |title: &str| {
        desk.session
            .as_ref()
            .unwrap()
            .rooms
            .iter()
            .find(|r| r.title == title)
            .unwrap()
            .id
    };
    let source = room_id("Edited");
    let target = room_id("Destination");
    click(&mut desk, "Destination · 版本 2");
    click(&mut desk, "从团队排期复用节目");
    click(&mut desk, &format!("Destination · #{target}"));
    click(&mut desk, &format!("Edited · #{source}"));
    click(&mut desk, "读取最新节目版本");
    assert_eq!(desk.versions.page.as_ref().unwrap().entries.len(), PAGE);
    click(&mut desk, "更早的节目版本");
    assert_eq!(desk.versions.page.as_ref().unwrap().entries.len(), 3);
    click(&mut desk, "核对版本");
    click(&mut desk, "选用第 2 段 · 内容相同");
    assert_eq!(desk.room.as_ref().unwrap().draft.rundown.items.len(), 2);
    click(&mut desk, "将所选内容应用到草稿");
    assert_eq!(desk.saved.as_ref().unwrap().rundown.items.len(), 2);
    let current = desk.room.as_ref().unwrap();
    assert!(
        current.id == target && current.revision == 2 && current.draft.rundown.items.len() == 1
    );
    assert_eq!(current.draft.rundown.items[0].title, "River");
    click(&mut desk, "保存团队草稿");
    let saved = desk.room.as_ref().unwrap();
    assert_eq!(saved.revision, 3);
    assert!(saved.draft.rundown.review_answers && saved.draft.rundown.show_captions);
    assert_eq!(desk.saved.as_ref(), Some(&saved.draft));
}

use super::*;
use orange_program::team::shortlist::Change;

impl Desk {
    pub(in crate::production::chat) fn click_question(
        &mut self,
        ctx: &egui::Context,
        s: &Value,
        label: &str,
        occurrence: usize,
    ) -> Option<(RowId, AudienceAction)> {
        let mut action = None;
        let mut draw = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1080., 760.),
                    )),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if let Some(result) = self.audience(ui, s, None) {
                            assert!(action.is_none());
                            action = Some(result);
                        }
                    });
                },
            )
        };
        draw(vec![]);
        let frame = draw(vec![]);
        let pos = frame
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(t) = &shape.shape
                    && t.galley.job.text == label
                {
                    let area = t.visual_bounding_rect().intersect(shape.clip_rect);
                    return area.is_positive().then(|| area.center());
                }
                None
            })
            .nth(occurrence)
            .unwrap_or_else(|| panic!("missing {label} {occurrence}"));
        for pressed in [true, false] {
            draw(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
        action
    }
}

#[test]
fn repeated_questions_respect_filters_source_identity_and_moderation() {
    let (mut desk, a, b) = start();
    let s = routes();
    enqueue(
        &a,
        Update::Page(page(vec![
            text("1", "same", "试播杯 Ａ２？"),
            text("2", "same", "试播杯 A2"),
            text("3", "another", "试播杯 A2?"),
            text("4", "different", "试播杯 A3?"),
        ])),
    );
    enqueue(&b, twitch("1", "试播杯 A2?"));
    desk.poll(&s, false, reject);
    let groups = |d: &Desk| inbox::topics(&d.rows(), &d.sources, now());
    let first = groups(&desk);
    assert_eq!(first.len(), 1);
    assert_eq!((first[0].accounts, first[0].ids.len()), (3, 4));
    assert!(inbox::topics(&desk.rows(), &desk.sources, now() + 601).is_empty());
    desk.only_focused = true;
    assert_eq!(groups(&desk)[0].accounts, 2);
    desk.filter = "Ａ２".into();
    assert!(groups(&desk).is_empty());
    desk.filter.clear();
    desk.only_focused = false;
    for id in [row(1, 0), row(1, 1)] {
        assert!(desk.reorder(id, Change::Add));
    }
    desk.only_shortlist = true;
    assert!(groups(&desk).is_empty());
    assert!(desk.reorder(row(3, 0), Change::Add));
    assert_eq!(groups(&desk)[0].accounts, 2);
    desk.only_shortlist = false;
    desk.begin_mute(row(1, 0), &s);
    desk.confirm_mute(&s).unwrap();
    assert_eq!(
        (groups(&desk)[0].accounts, groups(&desk)[0].ids.len()),
        (2, 2)
    );
    enqueue(
        &b,
        Update::Twitch(Notice::Event(orange_youtube::Event::Remove("1".into()))),
    );
    desk.poll(&s, false, reject);
    assert!(groups(&desk).is_empty());
    assert!(desk.shortlist().is_empty());
    assert_eq!(desk.rows().len(), 2);
    assert!(!desk.busy() && !desk.editing_card());
}

#[test]
fn original_selection_and_expired_anchors_never_follow_another_group() {
    let (mut d, a, b) = start();
    let s = routes();
    for tx in [&a, &b] {
        enqueue(
            tx,
            Update::Page(page(vec![
                text("cat", "guest", "小猫呢？"),
                text("dog", "other", "小狗呢？"),
            ])),
        );
    }
    d.poll(&s, false, reject);
    let ctx = egui::Context::default();
    let click = |d: &mut Desk, label: &str| assert!(d.click_question(&ctx, &s, label, 0).is_none());
    click(&mut d, "多人同问");
    click(&mut d, "查看原文");
    let anchor = d.topics.opened.unwrap().0;
    click(&mut d, "加入候选");
    assert_eq!(d.shortlist(), [anchor]);
    assert!(!d.busy() && d.number == 40);
    d.skip(anchor);
    click(&mut d, "查看原文");
    let other = d.topics.opened.unwrap().0;
    assert_ne!(other, anchor);
    assert!(
        matches!(d.click_question(&ctx,&s,"略过",0),Some((id,AudienceAction::Skip)) if id==other)
    );
    click(&mut d, "返回同问列表");
    assert!(d.topics.opened.is_none());
    d.release_with(reject).unwrap();
    assert!(!d.topics.enabled && d.rows().is_empty());
}

#[test]
fn all_pending_rows_contribute_before_pagination() {
    let (mut d, a, b) = start();
    for tx in [&a, &b] {
        enqueue(
            tx,
            Update::Page(page(
                (0..80)
                    .map(|i| text(&i.to_string(), &format!("a{i}"), "问价格"))
                    .collect(),
            )),
        );
    }
    let s = routes();
    d.poll(&s, false, reject);
    let ctx = egui::Context::default();
    let groups = inbox::topics(&d.rows(), &d.sources, now());
    assert_eq!((groups[0].accounts, groups[0].ids.len()), (160, 160));
    for label in ["多人同问", "查看原文", "下一页"] {
        assert!(d.click_question(&ctx, &s, label, 0).is_none());
    }
    assert_eq!(d.page, 1);
    let id = d.rows()[80].0;
    assert!(
        matches!(d.click_question(&ctx,&s,"略过",0),Some((picked,AudienceAction::Skip)) if picked==id)
    );
    assert_eq!(d.rows().len(), 160);
}

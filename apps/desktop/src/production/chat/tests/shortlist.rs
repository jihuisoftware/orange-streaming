use super::*;
use orange_program::team::shortlist::Change::*;

#[test]
fn shortlist_retains_order_across_floods_without_bypassing_expiry_or_moderation() {
    let (mut desk, a, b) = start();
    let state = routes();
    enqueue(&a, question("same", "first"));
    enqueue(&b, twitch("same", "second"));
    desk.poll(&state, false, reject);
    let (one, two) = (row(1, 0), row(3, 0));
    assert!(desk.reorder(one, Add) && desk.reorder(two, Add));
    assert!(!desk.reorder(one, Add));
    assert!(desk.reorder(two, First));
    for tx in [&a, &b] {
        enqueue(
            tx,
            Update::Page(page(
                (0..100)
                    .map(|n| text(&n.to_string(), &format!("user-{n}"), "traffic"))
                    .collect(),
            )),
        );
    }
    desk.poll(&state, false, reject);
    assert_eq!(desk.rows().len(), 160);
    assert_eq!(desk.shortlist(), [two, one]);
    assert_eq!(desk.rows()[0].1.text, "second");
    assert_eq!(desk.rows()[1].1.text, "first");
    desk.only_shortlist = true;
    desk.only_focused = true;
    assert_eq!(desk.rows().len(), 1);
    assert_eq!(desk.rows()[0].0, one);
    desk.only_focused = false;
    desk.filter = "seco".into();
    assert_eq!(desk.rows()[0].0, two);
    desk.filter.clear();
    assert_eq!(desk.rows().len(), 2);
    enqueue(
        &a,
        Update::Page(page(vec![
            json!({"id":"same","snippet":{"type":"tombstone","liveChatId":"fixture-chat"}}),
        ])),
    );
    desk.poll(&state, false, reject);
    assert_eq!(desk.shortlist(), [two]);
    assert!(!desk.reorder(one, Add));
    desk.sources.get_mut(&3).unwrap().inbox.expire(now() + 601);
    assert!(desk.shortlist().is_empty() && desk.rows().is_empty());
    assert!(!desk.reorder(two, Add));
    assert_eq!(desk.number, 40);
}

#[test]
fn shortlist_capacity_is_shared_and_a_failed_submission_preserves_the_question() {
    let (mut desk, a, b) = start();
    for tx in [&a, &b] {
        enqueue(
            tx,
            Update::Page(page(
                (0..12)
                    .map(|n| text(&n.to_string(), &format!("reader-{n}"), "question"))
                    .collect(),
            )),
        );
    }
    let s = routes();
    desk.poll(&s, false, reject);
    for serial in 0..10 {
        for target in [1, 3] {
            assert!(desk.reorder(row(target, serial), Add));
        }
    }
    assert!(!desk.reorder(row(1, 10), Add));
    let top = row(3, 9);
    assert!(desk.reorder(top, First));
    assert_eq!(desk.rows()[0].0, top);
    assert!(desk.submit(top, &s, 4, |_| false).is_err());
    assert_eq!(desk.rows()[0].0, top);
    desk.submit(top, &s, 4, |cmd| {
        assert_eq!(
            cmd["comment"],
            json!({"target":3,"number":41,"connection":73})
        );
        true
    })
    .unwrap();
    assert_eq!(desk.shortlist().len(), 19);
    assert!(!desk.reorder(top, Add));
    assert!(desk.reorder(row(1, 10), Add));
    desk.skip(row(1, 10));
    assert_eq!(desk.shortlist().len(), 19);
    enqueue(&b, Update::Twitch(Notice::Clear(now())));
    let mut withdrawn = vec![];
    desk.poll(&s, false, |v| {
        withdrawn.push(v);
        true
    });
    assert_eq!(
        withdrawn,
        [json!({"command":"withdraw_comment","number":41})]
    );
    assert_eq!(desk.shortlist().len(), 10);
    assert!(desk.shortlist().iter().all(|r| r.target == 1));
    desk.disconnect_all();
    assert!(desk.shortlist().is_empty());
}

fn frame(
    ctx: &egui::Context,
    desk: &mut Desk,
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Pos2)> {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1050., 680.),
            )),
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(desk.audience(ui, &routes(), None).is_none());
            });
        },
    )
    .shapes
    .into_iter()
    .filter_map(|s| {
        if let egui::Shape::Text(t) = s.shape {
            let r = t.visual_bounding_rect().intersect(s.clip_rect);
            return r
                .is_positive()
                .then(|| (t.galley.job.text.clone(), r.center()));
        }
        None
    })
    .collect()
}

#[test]
fn shortlist_controls_can_reorder_filter_and_release_without_selecting_or_publishing() {
    let (mut desk, a, b) = start();
    enqueue(&a, question("same", "first"));
    enqueue(&b, twitch("same", "second"));
    desk.poll(&routes(), false, reject);
    let ctx = egui::Context::default();
    let click = |d: &mut Desk, name: &str, n: usize| {
        frame(&ctx, d, vec![]);
        let list = frame(&ctx, d, vec![]);
        let pos = list
            .iter()
            .filter(|(label, _)| label == name)
            .nth(n)
            .unwrap_or_else(|| panic!("missing {name}"))
            .1;
        for pressed in [true, false] {
            frame(
                &ctx,
                d,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    };
    click(&mut desk, "加入候选", 0);
    click(&mut desk, "加入候选", 0);
    click(&mut desk, "置顶", 1);
    assert_eq!(desk.shortlist(), [row(3, 0), row(1, 0)]);
    click(&mut desk, "后移", 0);
    assert_eq!(desk.shortlist(), [row(1, 0), row(3, 0)]);
    click(&mut desk, "前移", 1);
    click(&mut desk, "只看候选", 0);
    click(&mut desk, "移出候选", 0);
    assert_eq!(desk.shortlist(), [row(1, 0)]);
    assert_eq!(desk.rows().len(), 1);
    click(&mut desk, "只看候选", 0);
    assert_eq!(desk.rows().len(), 2);
    assert!(!desk.busy() && !desk.editing_card() && desk.number == 40);
}

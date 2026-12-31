//! Several destinations can publish and moderate the same-looking messages.
//! Only local opaque row handles cross the UI boundary.
use super::*;
use tokio::sync::mpsc;

#[path = "hold.rs"]
mod hold;
#[path = "moderation.rs"]
mod moderation;
#[path = "shortlist.rs"]
mod shortlist;
#[path = "topics.rs"]
mod topics;

fn routes() -> Value {
    json!({"destinations":[
        {"destination":"target-3","enabled":true,"state":"sending","progress_age_ms":8,"connection":73},
        {"destination":"target-1","enabled":true,"state":"sending","progress_age_ms":1,"connection":17}
    ]})
}
fn start() -> (Desk, mpsc::Sender<Update>, mpsc::Sender<Update>) {
    start_with(Platform::Twitch)
}
fn start_with(other: Platform) -> (Desk, mpsc::Sender<Update>, mpsc::Sender<Update>) {
    let targets = [Platform::Youtube, Platform::Custom, other].map(|platform| Destination {
        platform,
        ..Default::default()
    });
    let mut desk = Desk::new(&targets, 40);
    assert_eq!(desk.sources.len(), 2);
    desk.model = "local".into();
    let mut connect = |target| {
        let (tx, rx) = mpsc::channel(64);
        let source = desk.sources.get_mut(&target).unwrap();
        source.video = format!("example_12{target}");
        source.login = "Owner".into();
        source.connect(Feed::new(rx).0);
        tx
    };
    let a = connect(1);
    let b = connect(3);
    (desk, a, b)
}
fn question(id: &str, body: &str) -> Update {
    Update::Page(page(vec![text(id, "same", body)]))
}
fn twitch(id: &str, body: &str) -> Update {
    let mut event = page(vec![text(id, "same", body)]);
    Update::Twitch(Notice::Event(event.events.pop().unwrap()))
}
fn enqueue(tx: &mpsc::Sender<Update>, msg: Update) {
    assert!(tx.try_send(msg).is_ok());
}
fn reject(_: Value) -> bool {
    panic!("unexpected control request")
}
fn row(target: usize, serial: u64) -> RowId {
    RowId { target, serial }
}

#[test]
fn independent_destinations_share_one_sequence_and_revoke_only_their_own_selection() {
    let (mut desk, a, b) = start();
    let mut s = routes();
    enqueue(&a, question("same", "第一路"));
    enqueue(&b, twitch("same", "第三路"));
    enqueue(&b, twitch("same", "重放"));
    desk.poll(&s, false, reject);
    assert_eq!(desk.rows().len(), 2);
    let first = row(1, 0);
    let third = row(3, 0);
    desk.focused = 3;
    desk.only_focused = true;
    assert_eq!(desk.rows()[0].0, third);
    desk.only_focused = false;
    desk.filter = "第一".into();
    assert_eq!(desk.rows()[0].0, first);
    desk.filter.clear();
    assert!(desk.submit(first, &s, 5, |_| false).is_err());
    assert_eq!(desk.rows().len(), 2);
    desk.submit(first, &s, 5, |cmd| {
        assert_eq!(cmd["question"], "第一路");
        assert_eq!(
            cmd["comment"],
            json!({"target":1,"number":41,"connection":17})
        );
        true
    })
    .unwrap();
    assert!(desk.submit(third, &s, 5, reject).is_err());
    s["cue"] = json!({"comment":{"target":3,"number":41}});
    desk.poll(&s, false, reject);
    assert!(desk.busy());
    s["cue"]["comment"]["target"] = json!(1);
    desk.poll(&s, false, reject);
    assert!(!desk.busy());
    s["destinations"][0]["progress_age_ms"] = json!(3001);
    assert!(desk.submit(third, &s, 5, reject).is_err());
    s["destinations"][0]["progress_age_ms"] = json!(1);
    s["destinations"][0]["connection"] = json!(74);
    desk.submit(third, &s, 5, |cmd| {
        assert_eq!(cmd["question"], "第三路");
        assert_eq!(
            cmd["comment"],
            json!({"target":3,"number":42,"connection":74})
        );
        true
    })
    .unwrap();
    enqueue(&a, Update::Stop("授权失效"));
    let mut sent = vec![];
    desk.poll(&s, false, |cmd| {
        sent.push(cmd);
        true
    });
    assert!(a.is_closed() && !b.is_closed());
    assert_eq!(sent, [json!({"command":"withdraw_comment","number":41})]);
    assert_eq!(desk.pending.unwrap().0, 3);
    let held = json!({"comment":{"number":42,"target":3}});
    assert!(desk.reviewable(&held));
    assert!(!desk.reviewable(&json!({"comment":{"number":42,"target":1}})));
    assert!(desk.reviewable(&json!({"comment":null})));
    enqueue(&b, Update::Twitch(Notice::Clear(now())));
    desk.poll(&s, false, |_| false);
    assert!(!desk.reviewable(&held));
    assert!(desk.busy());
    desk.poll(&s, false, |cmd| {
        sent.push(cmd);
        true
    });
    assert_eq!(sent[1], json!({"command":"withdraw_comment","number":42}));
    assert!(!desk.busy());
    desk.poll(&s, false, reject);
}

#[test]
fn cursor_loss_retires_old_choices_and_rechecks_only_the_first_replacement_page() {
    let (mut desk, a, b) = start();
    let s = routes();
    enqueue(&a, question("selected", "旧选答"));
    enqueue(&a, question("kept", "待选"));
    enqueue(&b, twitch("selected", "独立来源"));
    desk.poll(&s, false, reject);
    desk.submit(row(1, 0), &s, 5, |_| true).unwrap();
    let source = desk.sources.get_mut(&1).unwrap();
    source.inbox.pending[0].priority = Some(1);
    source.inbox.pending[0].screen_reply = true;
    source.inbox.hold.all = true;
    source.apply(question("held", "暂存"));
    source.inbox.hold.all = false;
    source.apply(Update::Retry("rate_limited", 2500, false));
    assert!(source.inbox.selected(41));
    assert_eq!(source.inbox.pending.len(), 1);
    enqueue(&a, Update::Retry("cursor_lost", 1000, true));
    desk.poll(&s, false, |_| false);
    let source = &desk.sources[&1];
    assert_eq!(source.inbox.withdraw, Some(41));
    assert!(source.inbox.pending.is_empty() && source.inbox.hold.rows.is_empty());
    assert_eq!(desk.rows().len(), 1);
    assert_eq!(desk.rows()[0].0, row(3, 0));
    enqueue(
        &a,
        Update::Page(page(vec![
            text("selected", "same", "已选"),
            text("kept", "same", "待选"),
            text("kept", "same", "重复"),
            text("held", "same", "仍需暂存"),
        ])),
    );
    let mut sent = vec![];
    desk.poll(&s, false, |cmd| {
        sent.push(cmd);
        true
    });
    assert_eq!(sent, [json!({"command":"withdraw_comment","number":41})]);
    let inbox = &desk.sources[&1].inbox;
    assert_eq!(inbox.accepted, 3);
    assert_eq!(inbox.pending.len(), 1);
    assert_eq!(inbox.pending[0].text, "待选");
    assert!(inbox.pending[0].priority.is_none() && inbox.pending[0].screen_reply);
    assert_ne!(inbox.pending[0].serial, 1);
    assert_eq!(inbox.hold.rows.len(), 1);
    assert_ne!(inbox.hold.rows[0].serial, 2);
    assert!(desk.submit(row(1, 1), &s, 5, reject).is_err());
    assert!(!desk.busy());
}

#[test]
fn recovery_does_not_replay_missing_reassigned_or_deleted_rows() {
    let mut inbox = Inbox::default();
    let t = now();
    let msg = |id: &str| text(id, id, "旧内容");
    inbox.apply(page(vec![msg("a"), msg("b"), msg("c")]).events, t - 1, t);
    inbox.cursor_lost();
    inbox.apply(
        page(vec![
            msg("a"),
            json!({"id":"a","snippet":{"type":"tombstone","liveChatId":"fixture-chat"}}),
            text("b", "new-author", "变更作者"),
            msg("new"),
        ])
        .events,
        t - 1,
        t,
    );
    assert_eq!(inbox.pending.len(), 1);
    inbox.apply(page(vec![msg("a"), msg("b"), msg("c")]).events, t - 1, t);
    assert_eq!(inbox.pending.len(), 1);
    assert_eq!(inbox.accepted, 4);
}

#[test]
fn stale_clicks_and_twitch_resets_cannot_mutate_other_pending_rows() {
    let (mut desk, a, b) = start();
    let mut s = routes();
    enqueue(&a, question("1", "一"));
    enqueue(&b, twitch("1", "二"));
    enqueue(&b, twitch("2", "三"));
    desk.poll(&s, false, reject);
    assert_eq!(desk.rows().len(), 3);
    enqueue(
        &b,
        Update::Twitch(Notice::Event(orange_youtube::Event::Remove("1".into()))),
    );
    desk.poll(&s, false, reject);
    assert!(desk.submit(row(3, 0), &s, 1, reject).is_err());
    desk.skip(row(3, 0));
    assert_eq!(desk.rows().len(), 2);
    assert_eq!(desk.sources[&3].inbox.pending[0].text, "三");
    enqueue(&b, Update::Twitch(Notice::Gap(2)));
    desk.poll(&s, false, reject);
    assert_eq!(desk.rows().len(), 1);
    assert_eq!(desk.rows()[0].0, row(1, 0));
    enqueue(&b, twitch("3", "四"));
    desk.poll(&s, false, reject);
    s["destinations"][0]["enabled"] = json!(false);
    desk.poll(&s, false, reject);
    assert!(b.is_closed() && !a.is_closed());
    assert_eq!(desk.rows().len(), 1);
    assert_eq!(desk.rows()[0].0, row(1, 0));
    desk.poll(&s, true, reject);
    assert!(a.is_closed() && desk.rows().is_empty());
}

#[test]
fn reconnecting_another_room_keeps_replay_markers_scoped_to_the_original() {
    let (mut desk, _a, b) = start();
    let source = desk.sources.get_mut(&3).unwrap();
    assert_eq!(source.room(), "owner");
    enqueue(&b, twitch("1", "第一场"));
    source.tick(&routes(), false);
    source.stop("已断开");
    assert!(b.is_closed());
    for (room, count) in [("another", 1), ("OWNER", 0)] {
        let (tx, rx) = mpsc::channel(2);
        source.login = room.into();
        source.connect(Feed::new(rx).0);
        enqueue(&tx, twitch("1", "第二场"));
        source.tick(&routes(), false);
        assert_eq!(source.inbox.pending.len(), count);
        source.stop("已断开");
    }
}

#[test]
fn target_switch_filter_and_disconnect_use_separate_widget_ids() {
    use egui::{Event, Pos2};
    let (mut desk, a, b) = start();
    enqueue(&a, question("one", "横屏留言"));
    enqueue(&b, twitch("one", "竖屏留言"));
    let state = routes();
    desk.poll(&state, false, reject);
    let ctx = egui::Context::default();
    let mut frame = |events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(1150., 860.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    desk.connections(ui, &state);
                    if let Some((id, pick)) = desk.audience(ui, &state, None) {
                        assert!(matches!(pick, AudienceAction::Skip));
                        desk.skip(id);
                    }
                });
            },
        )
        .shapes
        .into_iter()
        .filter_map(|shape| match shape.shape {
            egui::Shape::Text(t) => {
                Some((t.galley.job.text.clone(), t.visual_bounding_rect().center()))
            }
            _ => None,
        })
        .collect::<std::collections::HashMap<_, _>>()
    };
    frame(vec![]);
    let mut labels = frame(vec![]);
    assert!(labels.contains_key("横屏留言") && labels.contains_key("竖屏留言"));
    for name in [
        "目标 3 · Twitch · 正在核对频道 (1)",
        "只看目标 3",
        "断开并清空评论",
    ] {
        let pos = labels[name];
        for pressed in [true, false] {
            frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
        labels = frame(vec![]);
        if name == "只看目标 3" {
            assert!(!labels.contains_key("横屏留言") && labels.contains_key("竖屏留言"));
        }
    }
    assert!(!a.is_closed() && b.is_closed());
    assert_eq!(desk.sources[&1].inbox.pending.len(), 1);
}

#[test]
fn pointer_release_cannot_skip_a_different_row_after_removal() {
    // Use two identical platform labels so the next button occupies
    // the same pixels when the first message disappears.
    let (mut desk, a, b) = start_with(Platform::Youtube);
    let state = routes();
    enqueue(&a, question("one", "first"));
    enqueue(&b, question("one", "second"));
    desk.poll(&state, false, reject);
    let ctx = egui::Context::default();
    let frame = |desk: &mut Desk, events| {
        let rendered = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1150., 860.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some((id, pick)) = desk.audience(ui, &state, None) {
                        assert!(matches!(pick, AudienceAction::Skip));
                        desk.skip(id);
                    }
                });
            },
        );
        rendered
            .shapes
            .into_iter()
            .find_map(|shape| match shape.shape {
                egui::Shape::Text(t) if t.galley.job.text == "略过" => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap()
    };
    frame(&mut desk, vec![]);
    let pos = frame(&mut desk, vec![]);
    let pointer = |pressed| {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    };
    frame(&mut desk, pointer(true));
    let removed = json!({"id":"one","snippet":{"type":"tombstone","liveChatId":"fixture-chat"}});
    enqueue(&a, Update::Page(page(vec![removed])));
    desk.poll(&state, false, reject);
    let shifted = frame(&mut desk, pointer(false));
    assert!(shifted.distance(pos) < 4.);
    assert_eq!(desk.rows().len(), 1);
    assert_eq!(desk.rows()[0].1.text, "second");
    frame(&mut desk, pointer(true));
    frame(&mut desk, pointer(false));
    assert!(desk.rows().is_empty());
}

#[test]
fn all_sixteen_sources_are_bounded_and_one_busy_room_does_not_evict_another() {
    let targets = (1..=16)
        .map(|_| Destination {
            platform: Platform::Youtube,
            ..Default::default()
        })
        .collect::<Vec<_>>();
    let mut desk = Desk::new(&targets, 0);
    let mut senders = vec![];
    let mut routes = vec![];
    for (target, source) in &mut desk.sources {
        routes.push(json!({"destination":format!("target-{target}"),"enabled":true,"state":"sending","progress_age_ms":0,"connection":target}));
        let (tx, rx) = mpsc::channel(2);
        source.inbox.pace.enabled = false;
        source.video = format!("studio{target:05}");
        source.connect(Feed::new(rx).0);
        enqueue(
            &tx,
            Update::Page(page(
                (0..80)
                    .map(|i| text(&i.to_string(), "same", "同名留言"))
                    .collect(),
            )),
        );
        senders.push(tx);
    }
    let state = json!({"destinations":routes});
    desk.poll(&state, false, reject);
    assert_eq!(desk.rows().len(), 16 * 80);
    enqueue(&senders[0], question("new", "最新"));
    desk.poll(&state, false, reject);
    assert_eq!(desk.sources[&1].inbox.discarded, 1);
    assert_eq!(desk.sources[&16].inbox.discarded, 0);
    desk.page = 15;
    desk.filter = "最新".into();
    assert_eq!(desk.rows()[0].0, row(1, 80));
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            desk.audience(ui, &state, None);
        });
    });
    assert_eq!(desk.page, 0);
    desk.disconnect_all();
    assert!(senders.iter().all(mpsc::Sender::is_closed));
    assert!(desk.rows().is_empty());
}

#[test]
fn two_loopback_collectors_stay_live_during_a_single_revocation() {
    use std::{sync::atomic::Ordering::SeqCst, time::Duration};
    let targets =
        [Platform::Youtube, Platform::Custom, Platform::Twitch].map(|platform| Destination {
            platform,
            ..Default::default()
        });
    let youtube = contract::Service::new(false);
    let twitch = super::super::twitch::tests::Service::new(false);
    let mut desk = Desk::new(&targets, 0);
    let first = desk.sources.get_mut(&1).unwrap();
    first.video = contract::VIDEO.into();
    first.connect(youtube.subscribe());
    let third = desk.sources.get_mut(&3).unwrap();
    third.login = "owner".into();
    third.connect(twitch.subscribe());
    let s = routes();
    let pump = |desk: &mut Desk, until: fn(&Desk) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            desk.poll(&s, false, reject);
            if until(desk) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "{} / {}",
                desk.sources[&1].status,
                desk.sources[&3].status
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    pump(&mut desk, |d| {
        d.sources[&1].inbox.pending.len() == 2
            && d.sources[&3].inbox.pending.len() == 2
            && d.sources[&3].inbox.accepted == 3
    });
    assert_eq!(desk.rows().len(), 4);
    let original: Vec<_> = desk.rows().iter().map(|r| r.0).collect();
    for id in original {
        assert!(desk.reorder(id, orange_program::team::shortlist::Change::Add));
    }
    assert_eq!(desk.shortlist().len(), 4);
    youtube.flags.revoked.store(true, SeqCst);
    pump(&mut desk, |d| d.sources[&1].feed.is_none());
    assert!(desk.sources[&1].status.contains("授权"));
    assert!(desk.sources[&3].feed.is_some());
    assert_eq!(desk.rows().len(), 2);
    assert_eq!(desk.shortlist().len(), 2);
    twitch.flags.deleted.store(true, SeqCst);
    pump(&mut desk, |d| d.rows().len() == 1);
    assert_eq!(desk.rows()[0].0.target, 3);
    assert_eq!(desk.shortlist(), [desk.rows()[0].0]);
    twitch.flags.revoked.store(true, SeqCst);
    pump(&mut desk, |d| d.sources[&3].feed.is_none());
    assert!(desk.rows().is_empty() && desk.shortlist().is_empty());
}

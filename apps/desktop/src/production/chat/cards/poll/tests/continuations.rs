use super::*;

fn tied() -> (Desk, Value, [Sender<Update>; 2]) {
    let (mut desk, mut state, feeds) = live();
    desk.polls.form.excluded.insert(2);
    start(&mut desk, &mut state);
    feeds[0]
        .try_send(page(vec![
            vote("first", "alpha", "2"),
            vote("second", "beta", "4"),
        ]))
        .unwrap();
    desk.poll(&state, false, |_| true);
    assert_eq!(desk.polls.round.as_ref().unwrap().totals, [0, 1, 0, 1]);
    state["card"] = json!({"poll_version":1,"poll_continuations":true,"revision":4,"last":"expired","now_ms":6000});
    desk.poll(&state, false, |_| true);
    let r = desk.polls.round.as_mut().unwrap();
    assert!(matches!(r.phase, Phase::Draining(_)));
    r.phase = Phase::Draining(Instant::now() - DRAIN);
    desk.poll(&state, false, |_| true);
    assert_eq!(desk.polls.round.as_ref().unwrap().phase, Phase::Closed);
    (desk, state, feeds)
}

#[test]
fn next_round_uses_the_frozen_sources_and_only_fresh_votes_after_display() {
    let (mut d, mut s, [y, t]) = tied();
    d.polls.form.excluded.clear();
    let ctx = egui::Context::default();
    d.polls
        .prepare_review(&ctx, &d.sources, &s, Some(Next::Runoff))
        .unwrap();
    let board = &d.polls.review.as_ref().unwrap().board;
    assert_eq!(board.choices, ["小狗", "鹦鹉"]);
    assert_eq!(board.sources.len(), 1);
    assert_eq!(board.sources[0].target, 1);
    assert_eq!(board.continuation.as_ref().unwrap().originals, [2, 4]);
    let previous = d.polls.round.as_ref().unwrap().id.clone();
    let mut id = Value::Null;
    d.polls
        .submit(&d.sources, &s, |v| {
            assert!(!v.to_string().contains("alpha"));
            id = v["edit"]["id"].clone();
            true
        })
        .unwrap();
    assert_ne!(id, previous);
    y.try_send(page(vec![vote("before", "alpha", "1")]))
        .unwrap();
    d.poll(&s, false, |_| true);
    assert!(d.sources[&1].inbox.totals().is_err());
    s["card"]["id"] = id;
    s["card"]["revision"] = 5.into();
    s["card"]["start_sample_48k"] = 96000.into();
    s["card"]["remaining_ms"] = 27000.into();
    d.poll(&s, false, |_| true);
    assert!(d.polls.previous.is_none());
    assert_eq!(d.polls.round.as_ref().unwrap().totals, [0, 0]);
    y.try_send(page(vec![
        vote("first", "alpha", "1"),
        text_at("late", "beta", "1", now_ms() - 2000),
        vote("third", "alpha", "２"),
        vote("fourth", "alpha", "1"),
        vote("fifth", "beta", "2"),
    ]))
    .unwrap();
    t.try_send(Update::Twitch(Notice::Event(vote("other", "voter", "1"))))
        .unwrap();
    d.poll(&s, false, |_| true);
    assert_eq!(d.polls.round.as_ref().unwrap().totals, [0, 2]);
    assert!(d.sources[&2].inbox.totals().is_err());
    y.try_send(page(vec![Event::Remove("third".into())]))
        .unwrap();
    d.poll(&s, false, |_| true);
    assert_eq!(d.polls.round.as_ref().unwrap().totals, [0, 1]);
}

#[test]
fn failed_followup_keeps_the_closed_tally_only_while_the_source_is_valid() {
    let ctx = egui::Context::default();
    let (mut d, mut s, _feeds) = tied();
    let closed = d.polls.round.as_ref().unwrap().result().unwrap();
    d.polls
        .prepare_review(&ctx, &d.sources, &s, Some(Next::Runoff))
        .unwrap();
    assert!(d.polls.submit(&d.sources, &s, |_| false).is_err());
    assert_eq!(d.polls.round.as_ref().unwrap().result().unwrap(), closed);
    d.polls
        .prepare_review(&ctx, &d.sources, &s, Some(Next::Repeat))
        .unwrap();
    d.polls.submit(&d.sources, &s, |_| true).unwrap();
    let new_id = d.polls.round.as_ref().unwrap().id.clone();
    d.polls.round.as_mut().unwrap().phase = Phase::Starting(Instant::now() - WAIT);
    let mut commands = vec![];
    d.poll(&s, false, |v| {
        commands.push(v);
        true
    });
    assert_eq!(commands, [json!({"command":"hide_card","id":new_id})]);
    assert_eq!(d.polls.round.as_ref().unwrap().result().unwrap(), closed);
    assert!(d.polls.note.contains("已保留"));
    s["card"]["poll_continuations"] = false.into();
    assert!(
        d.polls
            .prepare_review(&ctx, &d.sources, &s, Some(Next::Runoff))
            .is_err()
    );
    s["card"]["poll_continuations"] = true.into();
    d.polls
        .prepare_review(&ctx, &d.sources, &s, Some(Next::Runoff))
        .unwrap();
    d.polls.submit(&d.sources, &s, |_| true).unwrap();
    d.sources.get_mut(&1).unwrap().stop("offline");
    d.poll(&s, false, |_| true);
    assert!(d.polls.round.is_none() && d.polls.previous.is_none());
}

#[test]
fn reviewing_a_successor_cannot_survive_scene_changes_or_stale_feed_approval() {
    let ctx = egui::Context::default();
    let (mut d, mut s, _feeds) = tied();
    d.polls
        .prepare_review(&ctx, &d.sources, &s, Some(Next::Runoff))
        .unwrap();
    s["scene"]["version"] = 999.into();
    assert!(
        d.polls
            .submit(&d.sources, &s, |_| panic!("old scene"))
            .is_err()
    );
    d.polls
        .prepare_review(&ctx, &d.sources, &s, Some(Next::Repeat))
        .unwrap();
    let _new = connect(&mut d, 1);
    d.sources.get_mut(&1).unwrap().apply(page(vec![]));
    assert!(
        d.polls
            .submit(&d.sources, &s, |_| panic!("changed source"))
            .is_err()
    );
    d.poll(&s, false, |_| true);
    assert!(d.polls.round.is_none());
}

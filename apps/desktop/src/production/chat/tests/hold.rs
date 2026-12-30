use super::*;
use orange_program::team::shortlist::Change;

fn live() -> Value {
    let mut s = routes();
    s["source"] = "publishing".into();
    s["session_id"] = "test-session".into();
    s
}

#[test]
fn comment_hold_normalizes_literals_and_never_reinterprets_pending_or_held_rows() {
    let mut inbox = Inbox::default();
    let t = now();
    let receive = |i: &mut Inbox, id: &str, body: &str| {
        i.apply(page(vec![text(id, id, body)]).events, t - 1, t);
    };
    receive(&mut inbox, "before", "A2 降价");
    for term in ["  ", "\u{200b}", "\n", "123456789012345678901234567890123"] {
        inbox.hold.draft = term.into();
        assert!(inbox.hold.add().is_err());
    }
    inbox.hold.draft = "  Ａ２　降价 ".into();
    inbox.hold.add().unwrap();
    inbox.hold.draft = "a2 降价".into();
    assert!(inbox.hold.add().is_err());
    receive(&mut inbox, "wide", "问A２   降\u{200b}价了吗");
    receive(&mut inbox, "space", "A 2 降价");
    receive(&mut inbox, "punctuation", "a2.降价");
    assert_eq!(inbox.hold.rows.len(), 1);
    assert_eq!(inbox.pending.len(), 3);
    assert_eq!(inbox.hold.rows[0].serial, 1);
    for i in 1..12 {
        inbox.hold.draft = format!("filter-{i}");
        inbox.hold.add().unwrap();
    }
    inbox.hold.draft = "overflow".into();
    assert!(inbox.hold.add().is_err());
    inbox.hold.terms.clear();
    receive(&mut inbox, "wide", "replay");
    receive(&mut inbox, "later", "Ａ２ 降价");
    assert_eq!(inbox.pending.len(), 4);
    let received = inbox.hold.rows[0].received;
    inbox.decide_held(1, true, t).unwrap();
    assert_eq!(inbox.pending.back().unwrap().received, received);
    assert!(inbox.decide_held(1, true, t).is_err());
    assert_eq!(inbox.accepted, 5);
}

#[test]
fn comment_hold_is_local_keeps_questions_out_of_approval_and_rechecks_connection() {
    let (mut d, a, b) = start();
    let mut s = live();
    d.sources.get_mut(&1).unwrap().inbox.hold.all = true;
    enqueue(&a, question("row", "private question"));
    enqueue(&b, twitch("row", "private question"));
    d.poll(&s, false, reject);
    let id = row(1, 0);
    assert_eq!(d.rows().len(), 1);
    assert_eq!(d.rows()[0].0.target, 3);
    assert!(!d.reorder(id, Change::Add));
    assert!(d.submit(id, &s, 5, reject).is_err());
    assert!(!d.sources[&1].inbox.available(0, now()));
    assert!(inbox::topics(&d.rows(), &d.sources, now()).is_empty());
    let src = d.sources.get_mut(&1).unwrap();
    src.review_held(&s, 0, true);
    s["destinations"][1]["connection"] = 18.into();
    assert!(src.confirm_held(&s).is_err());
    src.review_held(&s, 0, true);
    s["session_id"] = "different".into();
    assert!(src.confirm_held(&s).is_err());
    src.review_held(&s, 0, true);
    src.poll_epoch += 1;
    assert!(src.confirm_held(&s).is_err());
    src.review_held(&s, 0, true);
    src.confirm_held(&s).unwrap();
    assert_eq!(d.rows().len(), 2);
    assert_eq!(inbox::topics(&d.rows(), &d.sources, now()).len(), 1);
    d.submit(id, &s, 5, |cmd| {
        assert_eq!(cmd["comment"]["connection"], 18);
        assert_eq!(cmd["question"], "private question");
        true
    })
    .unwrap();
    enqueue(
        &a,
        Update::Page(page(vec![
            json!({"id":"row","snippet":{"type":"tombstone","liveChatId":"fixture-chat"}}),
        ])),
    );
    let mut cancelled = false;
    d.poll(&s, false, |cmd| {
        assert_eq!(cmd, json!({"command":"withdraw_comment","number":41}));
        cancelled = true;
        true
    });
    assert!(cancelled);
    assert_eq!(d.rows().len(), 1);
}

#[test]
fn comment_hold_preserves_ballots_pacing_mutes_and_provider_removals() {
    let mut i = Inbox::default();
    let t = now();
    let send = |i: &mut Inbox, items| i.apply(page(items).events, t - 1, t);
    send(&mut i, vec![text("before", "a", "visible")]);
    i.hold.all = true;
    i.start_poll((t - 5) * 1000, (t + 60) * 1000, 2);
    send(
        &mut i,
        vec![
            text("v", "a", "１"),
            text("a1", "a", "one"),
            text("a2", "a", "two"),
            text("a3", "a", "three"),
            text("b", "b", "four"),
        ],
    );
    assert_eq!(i.totals().unwrap(), [1, 0]);
    assert_eq!(i.pace.limited, 1);
    assert_eq!(i.held_for(0, t), 2);
    i.mute(0, t).unwrap();
    assert_eq!(i.hold.rows.len(), 1);
    assert_eq!(i.totals().unwrap(), [1, 0]);
    let serial = i.hold.rows[0].serial;
    send(
        &mut i,
        vec![
            json!({"snippet":{"type":"userBannedEvent","liveChatId":"fixture-chat","publishedAt":timestamp(),"userBannedDetails":{"banType":"permanent","bannedUserDetails":{"channelId":"b"}}}}),
        ],
    );
    assert!(i.decide_held(serial, true, t).is_err());
    send(&mut i, vec![text("c", "c", "other")]);
    i.clear_through(t + 1);
    assert!(i.hold.rows.is_empty());
    assert_eq!(i.totals().unwrap(), [0, 0]);
}

#[test]
fn comment_hold_caps_memory_preserves_the_existing_queue_and_expires_in_place() {
    let mut i = Inbox::default();
    let t = now();
    for n in 0..121 {
        i.hold.all = n >= 80;
        i.apply(
            page(vec![text(&n.to_string(), &n.to_string(), "question")]).events,
            t - 1,
            t,
        );
    }
    assert_eq!(
        (i.pending.len(), i.hold.rows.len(), i.hold.overflow),
        (80, 40, 1)
    );
    assert!(i.decide_held(80, true, t).is_err());
    assert_eq!(i.pending.front().unwrap().serial, 0);
    assert_eq!(i.hold.rows.front().unwrap().serial, 80);
    i.decide_held(80, false, t).unwrap();
    assert_eq!(i.hold.rows.len(), 39);
    assert!(i.decide_held(81, true, t + 603).is_err());
    assert!(i.hold.rows.is_empty() && i.pending.is_empty());
}

#[test]
fn comment_hold_withdrawal_cannot_redirect_review_or_reset_filters_on_retry() {
    let (mut d, _a, b) = start();
    let s = live();
    d.sources.get_mut(&3).unwrap().inbox.hold.all = true;
    enqueue(&b, Update::Twitch(Notice::Ready));
    enqueue(&b, twitch("one", "first"));
    enqueue(&b, twitch("two", "second"));
    d.poll(&s, false, reject);
    let src = d.sources.get_mut(&3).unwrap();
    src.review_held(&s, 0, true);
    assert!(src.inbox.hold.review.is_some());
    enqueue(
        &b,
        Update::Twitch(Notice::Event(orange_youtube::Event::Remove("one".into()))),
    );
    d.poll(&s, false, reject);
    let src = d.sources.get_mut(&3).unwrap();
    assert!(src.confirm_held(&s).is_err());
    assert_eq!(src.inbox.hold.rows[0].serial, 1);
    enqueue(&b, Update::Twitch(Notice::Gap(2)));
    enqueue(&b, Update::Twitch(Notice::Ready));
    enqueue(&b, twitch("two", "replay"));
    enqueue(&b, twitch("three", "after gap"));
    d.poll(&s, false, reject);
    let src = d.sources.get_mut(&3).unwrap();
    assert_eq!(src.inbox.hold.rows.len(), 1);
    assert_eq!(src.inbox.hold.rows[0].text, "after gap");
    assert!(src.inbox.pending.is_empty());
    src.stop("done");
    assert!(!src.inbox.hold.all && src.inbox.hold.rows.is_empty());
}

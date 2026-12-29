use super::*;
use orange_program::team::shortlist::Change;

#[test]
fn same_nickname_and_another_destination_are_independent_and_replays_stay_hidden() {
    let (mut desk, a, b) = start();
    let s = routes();
    enqueue(
        &a,
        Update::Page(page(vec![
            text("first", "same", "one"),
            text("second", "same", "two"),
            text("other", "different", "three"),
        ])),
    );
    enqueue(&b, twitch("first", "elsewhere"));
    desk.poll(&s, false, reject);
    for id in [row(1, 0), row(1, 1), row(3, 0)] {
        assert!(desk.reorder(id, Change::Add));
    }
    desk.begin_mute(row(1, 1), &s);
    assert_eq!(
        desk.sources[&1].inbox.mute_impact(1, now()),
        Some((2, 2, None))
    );
    desk.confirm_mute(&s).unwrap();
    assert_eq!(desk.shortlist(), [row(3, 0)]);
    assert_eq!(desk.sources[&1].inbox.pending[0].text, "three");
    enqueue(&a, question("filtered", "never restored"));
    enqueue(&b, twitch("filtered", "still visible"));
    desk.poll(&s, false, reject);
    let list = desk.sources[&1].inbox.mutes();
    assert_eq!((list[0].number, list[0].filtered), (2, 1));
    assert_eq!(desk.sources[&3].inbox.pending.len(), 2);
    desk.sources.get_mut(&1).unwrap().inbox.unmute(2);
    enqueue(&a, question("filtered", "replayed"));
    enqueue(&a, question("fresh", "new question"));
    desk.poll(&s, false, reject);
    let src = &desk.sources[&1].inbox;
    assert_eq!(
        src.pending
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>(),
        ["three", "new question"]
    );
    assert_eq!(src.discarded, 4);
    assert_eq!(desk.number, 40);
}

#[test]
fn late_clicks_cannot_follow_a_withdrawal_new_connection_or_changed_selection() {
    let (mut desk, a, _b) = start();
    let mut s = routes();
    s["session_id"] = "room".into();
    enqueue(&a, question("first", "a"));
    enqueue(&a, question("second", "b"));
    desk.poll(&s, false, reject);
    let id = row(1, 0);
    desk.begin_mute(id, &s);
    let mut other = s.clone();
    other["session_id"] = "replacement".into();
    assert!(desk.confirm_mute(&other).is_err());
    desk.begin_mute(id, &s);
    s["destinations"][1]["connection"] = 21.into();
    assert!(desk.confirm_mute(&s).is_err());
    desk.begin_mute(id, &s);
    desk.submit(row(1, 1), &s, 1, |_| true).unwrap();
    assert!(desk.confirm_mute(&s).is_err());
    desk.begin_mute(id, &s);
    enqueue(
        &a,
        Update::Page(page(vec![
            json!({"id":"first","snippet":{"type":"tombstone","liveChatId":"fixture-chat"}}),
        ])),
    );
    desk.poll(&s, false, reject);
    assert!(desk.mute_review.is_none() && desk.confirm_mute(&s).is_err());
    assert!(desk.sources[&1].inbox.mutes().is_empty());
}

#[test]
fn muting_a_shortlisted_followup_withdraws_only_the_matching_selection_and_retries() {
    let (mut desk, a, _b) = start();
    let mut s = routes();
    enqueue(&a, question("first", "a"));
    enqueue(&a, question("second", "b"));
    desk.poll(&s, false, reject);
    desk.submit(row(1, 0), &s, 1, |_| true).unwrap();
    s["cue"] = json!({"comment":{"number":41,"target":1,"connection":17},"state":"thinking"});
    desk.poll(&s, false, reject);
    assert!(desk.reviewable(&s["cue"]));
    assert!(desk.reorder(row(1, 1), Change::Add));
    desk.begin_mute(row(1, 1), &s);
    desk.confirm_mute(&s).unwrap();
    assert!(!desk.reviewable(&s["cue"]) && desk.answer.is_none());
    let mut requests = vec![];
    desk.poll(&s, false, |cmd| {
        requests.push(cmd);
        false
    });
    assert!(desk.busy());
    desk.poll(&s, false, |cmd| {
        requests.push(cmd);
        true
    });
    desk.poll(&s, false, reject);
    assert!(!desk.busy());
    assert_eq!(
        requests,
        vec![json!({"command":"withdraw_comment","number":41}); 2]
    );
    assert_eq!(desk.sources[&1].withdrawals, 1);
}

#[test]
fn a_mute_does_not_change_valid_ballots_or_override_a_provider_ban() {
    let mut inbox = Inbox::default();
    let timestamp = now();
    inbox.start_poll((timestamp - 5) * 1000, (timestamp + 60) * 1000, 2);
    let apply =
        |inbox: &mut Inbox, items| inbox.apply(page(items).events, timestamp - 1, timestamp);
    apply(
        &mut inbox,
        vec![text("question", "same", "hello"), text("yes", "same", "１")],
    );
    assert_eq!(inbox.totals().unwrap(), [1, 0]);
    let ticket = inbox.mute(0, timestamp).unwrap();
    assert_eq!(inbox.totals().unwrap(), [1, 0]);
    apply(
        &mut inbox,
        vec![json!({"id":"yes","snippet":{"type":"tombstone","liveChatId":"fixture-chat"}})],
    );
    assert_eq!(inbox.totals().unwrap(), [0, 0]);
    apply(
        &mut inbox,
        vec![text("no", "same", "2"), text("hidden", "same", "message")],
    );
    assert_eq!(inbox.totals().unwrap(), [0, 1]);
    assert!(inbox.pending.is_empty());
    apply(
        &mut inbox,
        vec![
            json!({"snippet":{"type":"userBannedEvent","liveChatId":"fixture-chat","publishedAt":chrono::Utc::now().to_rfc3339(),"userBannedDetails":{"banType":"permanent","bannedUserDetails":{"channelId":"same"}}}}),
        ],
    );
    inbox.unmute(ticket);
    apply(
        &mut inbox,
        vec![text("still-banned", "same", "not eligible")],
    );
    assert!(inbox.pending.is_empty());
    assert_eq!(inbox.totals().unwrap(), [0, 0]);
}

#[test]
fn temporary_gap_keeps_filter_but_explicit_disconnect_clears_it() {
    let (mut desk, _a, b) = start();
    let s = routes();
    enqueue(&b, twitch("first", "one"));
    desk.poll(&s, false, reject);
    desk.begin_mute(row(3, 0), &s);
    desk.confirm_mute(&s).unwrap();
    enqueue(&b, Update::Twitch(Notice::Gap(2)));
    enqueue(&b, Update::Twitch(Notice::Ready));
    enqueue(&b, twitch("second", "two"));
    desk.poll(&s, false, reject);
    let src = desk.sources.get_mut(&3).unwrap();
    assert!(src.inbox.pending.is_empty());
    assert_eq!(src.inbox.mutes()[0].filtered, 1);
    src.stop("disconnected");
    assert!(src.inbox.mutes().is_empty());
    let (tx, rx) = mpsc::channel(4);
    src.connect(Feed::new(rx).0);
    enqueue(&tx, twitch("second", "replay"));
    enqueue(&tx, twitch("third", "three"));
    src.tick(&s, false);
    assert_eq!(src.inbox.pending.len(), 1);
    assert_eq!(src.inbox.pending[0].text, "three");
}

#[test]
fn bounded_mutes_do_not_evict_another_account() {
    let mut inbox = Inbox::default();
    let t = now();
    inbox.apply(
        page(
            (0..65)
                .map(|i| text(&format!("m-{i}"), &format!("viewer-{i}"), "same name"))
                .collect(),
        )
        .events,
        t - 1,
        t,
    );
    for serial in 0..64 {
        inbox.mute(serial, t).unwrap();
    }
    assert!(inbox.mute(64, t).is_err());
    assert_eq!(inbox.pending.len(), 1);
    assert_eq!(inbox.mutes().len(), 64);
    inbox.unmute(1);
    assert!(inbox.mute(64, t).is_ok());
}

use super::super::tests::{connect, synthetic};
use super::*;
use crate::production::{
    Destination, Platform,
    chat::{Desk, Inbox, Notice, Update, now},
};
use chrono::Utc;
use orange_youtube::{Event, Page};
use tokio::sync::mpsc::Sender;
mod continuations;
#[cfg(any(windows, target_os = "macos"))]
mod followup;
#[cfg(any(windows, target_os = "macos"))]
mod output;

fn text_at(id: &str, author: &str, text: &str, at_ms: i64) -> Event {
    Event::Text {
        id: id.into(),
        author_id: author.into(),
        author: "private-name".into(),
        text: text.into(),
        at: chrono::DateTime::from_timestamp_millis(at_ms).unwrap(),
    }
}
fn vote(id: &str, author: &str, text: &str) -> Event {
    text_at(id, author, text, now_ms())
}
fn page(events: Vec<Event>) -> Update {
    Update::Page(Page {
        channel: "synthetic-channel".into(),
        chat: "synthetic-chat".into(),
        next: None,
        wait_ms: 1000,
        ended: false,
        events,
    })
}

fn subscribe(desk: &mut Desk) -> [Sender<Update>; 2] {
    let first = connect(desk, 1);
    let other = connect(desk, 2);
    desk.sources.get_mut(&1).unwrap().apply(page(vec![]));
    desk.sources
        .get_mut(&2)
        .unwrap()
        .apply(Update::Twitch(Notice::Ready));
    desk.polls.form = Form::example();
    [first, other]
}

fn live() -> (Desk, Value, [Sender<Update>; 2]) {
    let mut desk = Desk::new(
        &[Platform::Youtube, Platform::Twitch].map(|platform| Destination {
            platform,
            ..Default::default()
        }),
        0,
    );
    let mut s = synthetic();
    s["card"]["poll_version"] = 1.into();
    let tx = subscribe(&mut desk);
    (desk, s, tx)
}
fn start(desk: &mut Desk, s: &mut Value) {
    desk.polls
        .preview(&egui::Context::default(), &desk.sources, s)
        .unwrap();
    let mut id = Value::Null;
    desk.polls
        .submit(&desk.sources, s, |cmd| {
            id = cmd["edit"]["id"].clone();
            assert!(!cmd.to_string().contains("private"));
            true
        })
        .unwrap();
    let card = &mut s["card"];
    card["id"] = id;
    card["start_sample_48k"] = 48000.into();
    card["revision"] = 3.into();
    card["remaining_ms"] = 30000.into();
    desk.poll(s, false, |_| true);
    assert_eq!(desk.polls.round.as_ref().unwrap().phase, Phase::Open);
}

#[test]
fn only_exact_new_numbers_count_and_moderation_survives_queue_eviction() {
    let mut inbox = Inbox::default();
    let t = now_ms() - 2000;
    inbox.start_poll(t, t + 1000, 3);
    let events = vec![
        text_at("before", "a", "1", t - 1),
        text_at("boundary", "a", "1", t),
        text_at("retry", "a", "3", t + 1),
        text_at("boundary", "b", "2", t + 1),
        text_at("leading", "c", " ２ ", t + 1),
        text_at("over", "d", "4", t + 1),
        text_at("tail", "e", "2 3", t + 1),
        text_at("free", "f", "选1", t + 1),
        text_at("late", "g", "3", t + 1000),
        text_at("deleted", "h", "3", t + 3),
        Event::Remove("deleted".into()),
    ];
    inbox.apply(events, now() - 10, now());
    assert_eq!(inbox.totals().unwrap(), [1, 1, 0]);
    assert_eq!(inbox.pending.len(), 5);
    // Keep the eviction regression with a single unrestricted author.
    inbox.pace.enabled = false;
    inbox.apply(
        (0..90)
            .map(|i| vote(&format!("q{i}"), "a", "hello"))
            .collect(),
        now() - 10,
        now(),
    );
    assert_eq!(inbox.pending.len(), 80);
    assert_eq!(inbox.totals().unwrap(), [1, 1, 0]);
    inbox.apply(vec![Event::Remove("boundary".into())], now() - 10, now());
    assert_eq!(inbox.totals().unwrap(), [0, 1, 0]);
    inbox.apply(
        vec![Event::Ban {
            author_id: "c".into(),
            at: Utc::now(),
            seconds: None,
        }],
        now() - 10,
        now(),
    );
    assert_eq!(inbox.totals().unwrap(), [0, 0, 0]);
    inbox.apply(
        vec![
            text_at("again", "a", "3", t + 100),
            text_at("banned", "c", "1", t + 101),
        ],
        now() - 10,
        now(),
    );
    assert_eq!(inbox.totals().unwrap(), [0, 0, 1]);
    inbox.clear_through(now());
    assert_eq!(inbox.totals().unwrap(), [0; 3]);
    inbox.clear();
    assert!(inbox.totals().is_err());
}

#[test]
fn never_publish_a_truncated_count_or_reuse_the_previous_voter_set() {
    let mut inbox = Inbox::default();
    let t = now_ms();
    inbox.start_poll(t - 1000, t + 8000, 2);
    let votes = (0..=MAX_VOTERS)
        .map(|i| text_at(&format!("message-{i}"), &format!("viewer-{i}"), "1", t))
        .collect();
    inbox.apply(votes, now() - 10, now());
    assert!(inbox.totals().is_err());
    assert!(inbox.pending.is_empty());
    inbox.end_poll();
    inbox.start_poll(t - 1000, t + 8000, 2);
    inbox.apply(
        vec![
            vote("message-1", "viewer-1", "2"),
            vote("new", "viewer-2", "2"),
        ],
        now() - 10,
        now(),
    );
    assert_eq!(inbox.totals().unwrap(), [0, 1]);
}

#[test]
fn selected_chats_have_independent_voters_and_late_deletes_update_only_their_own_total() {
    let (mut d, mut s, [youtube, twitch]) = live();
    start(&mut d, &mut s);
    youtube
        .try_send(page(vec![
            vote("same", "author", "１"),
            vote("another", "author", "3"),
        ]))
        .unwrap();
    twitch
        .try_send(Update::Twitch(Notice::Event(vote("same", "author", "2"))))
        .unwrap();
    d.poll(&s, false, |_| true);
    let round = d.polls.round.as_mut().unwrap();
    round.simulate(0);
    assert_eq!(round.totals, [1, 1, 0, 0]);
    assert_eq!(round.per_target, [vec![1, 0, 0, 0], vec![0, 1, 0, 0]]);
    assert!(round.result().is_err());
    assert!(round.finish_early(&mut d.sources, |_| false).is_err());
    assert_eq!(round.phase, Phase::Open);
    round.finish_early(&mut d.sources, |_| true).unwrap();
    s["card"] = json!({"poll_version":1,"now_ms":4500,"revision":4,"last":"hidden"});
    d.poll(&s, false, |_| true);
    assert!(matches!(
        d.polls.round.as_ref().unwrap().phase,
        Phase::Draining(_)
    ));
    youtube
        .try_send(page(vec![Event::Remove("same".into())]))
        .unwrap();
    d.poll(&s, false, |_| true);
    assert_eq!(d.polls.round.as_ref().unwrap().totals, [0, 1, 0, 0]);
    d.polls.round.as_mut().unwrap().phase = Phase::Draining(Instant::now() - DRAIN);
    d.poll(&s, false, |_| true);
    assert!(d.sources.values().all(|src| src.inbox.totals().is_err()));
    d.polls
        .preview(&egui::Context::default(), &d.sources, &s)
        .unwrap();
    let mut sent = Value::Null;
    d.polls
        .submit(&d.sources, &s, |v| {
            sent = v;
            true
        })
        .unwrap();
    assert_eq!(sent["edit"]["spec"]["counts"], json!([0, 1, 0, 0]));
    assert!(!sent.to_string().contains("author"));
}

#[test]
fn reconnection_expiry_and_interruption_invalidate_only_the_approved_poll() {
    let ctx = egui::Context::default();
    let (mut d, mut s, _tx) = live();
    d.polls.form.excluded.insert(2);
    d.polls.preview(&ctx, &d.sources, &s).unwrap();
    let _fresh = connect(&mut d, 1);
    d.sources.get_mut(&1).unwrap().apply(page(vec![]));
    assert!(
        d.polls
            .submit(&d.sources, &s, |_| panic!("stale feed"))
            .is_err()
    );
    start(&mut d, &mut s);
    assert!(d.sources[&2].inbox.totals().is_err());
    d.sources.get_mut(&2).unwrap().stop("offline");
    d.poll(&s, false, |_| true);
    assert!(d.polls.round.is_some());
    d.sources
        .get_mut(&1)
        .unwrap()
        .apply(Update::Retry("network_error", 2000, false));
    d.poll(&s, false, |_| false);
    assert!(d.polls.round.is_none());
    assert!(d.sources[&1].inbox.totals().is_err());
    let mut hides = vec![];
    d.poll(&s, false, |v| {
        hides.push(v);
        true
    });
    assert_eq!(hides, [json!({"command":"hide_card","id":s["card"]["id"]})]);
    for reason in [
        "replaced",
        "covered",
        "controller_lost",
        "hidden",
        "source_lost",
        "detached",
    ] {
        let (mut d, mut state, _tx) = live();
        start(&mut d, &mut state);
        state["card"] = json!({"revision":4,"last":reason,"poll_version":1});
        d.poll(&state, false, |_| true);
        assert!(d.polls.round.is_none());
        assert!(d.sources.values().all(|src| src.inbox.totals().is_err()));
    }
}

#[test]
fn rehearsal_cannot_be_mixed_with_connected_or_reserved_destinations() {
    let mut s = synthetic();
    assert!(Form::example().prepare(&Sources::new(), &s).is_err());
    s["destinations"] = json!([]);
    let board = Form::example().prepare(&Sources::new(), &s).unwrap();
    assert!(board.graphic().unwrap().text.starts_with("模拟投票"));
    let mut d = Desk::default();
    d.polls.form = Form::example();
    assert!(
        d.polls
            .preview(&egui::Context::default(), &d.sources, &s)
            .is_err()
    );
    s["card"]["poll_version"] = 1.into();
    start(&mut d, &mut s);
    let round = d.polls.round.as_mut().unwrap();
    round.simulate(0);
    round.simulate(2);
    s["card"] = json!({"revision":4,"last":"expired","poll_version":1});
    d.poll(&s, false, |_| true);
    let round = d.polls.round.as_mut().unwrap();
    round.simulate(0);
    let result = round.result().unwrap();
    assert!(result.graphic().unwrap().text.starts_with("模拟结果"));
    assert_eq!(result.counts, Some(vec![1, 0, 1, 0]));
    round.phase = Phase::Posting(Instant::now() - WAIT);
    d.poll(&s, false, |_| {
        panic!("a timeout cannot post the result again")
    });
    assert_eq!(d.polls.round.as_ref().unwrap().result().unwrap(), result);
    assert!(d.polls.note.contains("已保留"));
}

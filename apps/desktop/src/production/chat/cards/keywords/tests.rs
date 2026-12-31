use super::super::tests::{connect, synthetic};
use super::*;
use crate::production::{
    Platform,
    chat::{Desk, Update},
};
use orange_program::scene::card::deck::Deck;
use orange_youtube::Event;
use tokio::sync::mpsc::Sender;
mod output;
mod reactions;

fn cards() -> CardLibrary {
    let deck = Deck::from_json(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/templates/PetStreetAnswers.orange-cards"
    )))
    .unwrap();
    let mut cards = CardLibrary::default();
    cards.update(&deck.cards);
    cards
}
fn select(cards: &CardLibrary) -> Selection {
    let mut sel = Selection::default();
    sel.targets.insert(1);
    sel.cards
        .extend(cards.rows().iter().take(2).map(|(k, _)| *k));
    sel
}
fn message(id: &str, author: &str, text: &str) -> Event {
    Event::Text {
        id: id.into(),
        author_id: author.into(),
        author: "private author".into(),
        text: text.into(),
        at: chrono::Utc::now(),
    }
}
fn accept(d: &mut Desk, target: usize, event: Event) {
    d.sources
        .get_mut(&target)
        .unwrap()
        .inbox
        .apply(vec![event], now() - 60, now());
}
fn setup() -> (Desk, Value, Sender<Update>) {
    let mut d = Desk::from_platforms([(1, Platform::Youtube)], 0);
    let tx = connect(&mut d, 1);
    d.sources.get_mut(&1).unwrap().reading = true;
    let mut s = synthetic();
    s["card"]["keyword_version"] = 1.into();
    s["card"]["reply_version"] = 1.into();
    s["card"]["ticker_version"] = 1.into();
    (d, s, tx)
}
fn approve(d: &mut Desk, s: &Value, sel: &Selection, cards: &CardLibrary) {
    let ctx = egui::Context::default();
    let mut review = Review::new(&ctx, sel.plan(&d.sources, s, cards).unwrap()).unwrap();
    for i in 1..review.plan.rules.len() {
        review.page(&ctx, i).unwrap();
    }
    d.keywords.active = Some(
        review
            .confirm(sel.plan(&d.sources, s, cards).unwrap(), &d.sources)
            .unwrap(),
    );
}
fn tick(d: &mut Desk, s: &Value, busy: bool) -> Vec<Value> {
    let mut sent = Vec::new();
    d.keywords.tick(&mut d.sources, s, false, busy, &mut |v| {
        sent.push(v);
        true
    });
    sent
}

#[test]
fn keyword_aliases_share_approval_moderation_and_the_single_viewer_allowance() {
    let (mut desk, s, _tx) = setup();
    let cards = cards();
    let mut sel = select(&cards);
    let a = cards.rows()[0].0;
    let b = cards.rows()[1].0;
    sel.aliases.insert(a, "桔子\nOrange".into());
    sel.aliases.insert(b, "orange".into());
    assert!(sel.plan(&desk.sources, &s, &cards).is_err());
    sel.aliases.insert(b, "小豆".into());
    let ctx = egui::Context::default();
    let mut review = Review::new(&ctx, sel.plan(&desk.sources, &s, &cards).unwrap()).unwrap();
    review.page(&ctx, 1).unwrap();
    sel.aliases.insert(a, "桔子\n小橘".into());
    assert!(
        review
            .confirm(sel.plan(&desk.sources, &s, &cards).unwrap(), &desk.sources)
            .is_err()
    );
    accept(&mut desk, 1, message("old", "earlier", "小橘"));
    approve(&mut desk, &s, &sel, &cards);
    sel.aliases.clear();
    desk.sources.get_mut(&1).unwrap().inbox.hold.all = true;
    accept(&mut desk, 1, message("hold", "held", "小橘"));
    assert!(tick(&mut desk, &s, false).is_empty());
    desk.sources.get_mut(&1).unwrap().inbox.hold.all = false;
    accept(&mut desk, 1, message("one", "same", " 桔子 "));
    let sent = tick(&mut desk, &s, false);
    assert_eq!(sent.len(), 1);
    assert!(!sent[0].to_string().contains("桔子"));
    assert_eq!(
        sent[0]["edit"]["spec"]["reply"]["text"],
        cards.rows()[0].1.text
    );
    let active = desk.keywords.active.as_mut().unwrap();
    active.lease = None;
    active.last = None;
    active.eligible_since_ms = 0;
    accept(&mut desk, 1, message("two", "same", "小豆"));
    assert!(tick(&mut desk, &s, false).is_empty());
    accept(&mut desk, 1, message("three", "new", "小豆"));
    let next = tick(&mut desk, &s, false);
    assert_eq!(next.len(), 1);
    assert_eq!(next[0]["edit"]["spec"]["ticker"]["direction"], "left");
    assert!(!next[0].to_string().contains("小豆"));
}

#[test]
fn keyword_review_freezes_every_reply_and_connection() {
    let (d, s, _tx) = setup();
    let cards = cards();
    let mut sel = select(&cards);
    let new = || {
        Review::new(
            &egui::Context::default(),
            sel.plan(&d.sources, &s, &cards).unwrap(),
        )
        .unwrap()
    };
    let review = new();
    assert_eq!(review.image.spec.title, "主播回复");
    assert!(
        review
            .confirm(sel.plan(&d.sources, &s, &cards).unwrap(), &d.sources)
            .is_err()
    );
    let mut review = new();
    review.page(&egui::Context::default(), 1).unwrap();
    let mut other = s.clone();
    other["destinations"][0]["connection"] = 99.into();
    assert!(
        review
            .confirm(sel.plan(&d.sources, &other, &cards).unwrap(), &d.sources)
            .is_err()
    );
    let mut changed = cards.rows()[0].1.clone();
    changed.title = "123".into();
    assert!(Rule::from_card(&changed, false).is_err());
    changed.title = "Kitty".into();
    changed.seconds = 31;
    assert!(Rule::from_card(&changed, false).is_err());
    changed.seconds = 3;
    let r = Rule::from_card(&changed, false).unwrap();
    assert!(r.matches("  KITTY "));
    assert!(!r.matches("hello kitty"));
    assert!(!r.matches("kit\u{200b}ty"));
    let mut duplicate = changed.clone();
    duplicate.title = "kitty".into();
    let mut other = CardLibrary::default();
    other.update(&[changed, duplicate]);
    assert!(select(&other).plan(&d.sources, &s, &other).is_err());
    sel.targets.insert(2);
    assert!(sel.plan(&d.sources, &s, &cards).is_err());
}

#[test]
fn keyword_triggers_skip_backlog_holds_busy_cooldown_muted_rows_and_extra_matches() {
    let (mut d, s, _tx) = setup();
    let cards = cards();
    accept(&mut d, 1, message("past", "author", "豆豆"));
    approve(&mut d, &s, &select(&cards), &cards);
    assert!(tick(&mut d, &s, false).is_empty());
    let mut delayed = message("delayed", "early", "豆豆");
    if let Event::Text { at, .. } = &mut delayed {
        *at -= chrono::Duration::seconds(2);
    }
    accept(&mut d, 1, delayed);
    accept(&mut d, 1, message("ordinary", "ordinary", "豆豆你好"));
    assert!(tick(&mut d, &s, false).is_empty());
    d.sources.get_mut(&1).unwrap().inbox.hold.all = true;
    accept(&mut d, 1, message("held", "h", "豆豆"));
    assert!(tick(&mut d, &s, false).is_empty());
    let inbox = &mut d.sources.get_mut(&1).unwrap().inbox;
    inbox.hold.all = false;
    inbox
        .decide_held(inbox.hold.rows[0].serial, true, now())
        .unwrap();
    assert!(tick(&mut d, &s, false).is_empty());
    accept(&mut d, 1, message("busy", "b", "豆豆"));
    assert!(tick(&mut d, &s, true).is_empty());
    assert!(tick(&mut d, &s, false).is_empty());
    accept(&mut d, 1, message("muted", "m", "橘子"));
    let inbox = &mut d.sources.get_mut(&1).unwrap().inbox;
    inbox
        .mute(inbox.pending.back().unwrap().serial, now())
        .unwrap();
    accept(&mut d, 1, message("mute-again", "m", "豆豆"));
    assert!(tick(&mut d, &s, false).is_empty());
    accept(&mut d, 1, message("private-match", "x", "  豆豆  "));
    accept(&mut d, 1, message("extra", "y", "橘子"));
    let sent = tick(&mut d, &s, false);
    assert_eq!(sent.len(), 1);
    let edit = &sent[0]["edit"];
    assert_eq!(edit["keyword_reply"], true);
    assert_eq!(edit["spec"]["ticker"]["spec"]["title"], "主播回复");
    assert_eq!(edit["spec"]["ticker"]["direction"], "left");
    assert!(edit["read_aloud"].is_null() && !edit.to_string().contains("private"));
    let mut shown = s.clone();
    shown["card"]["id"] = edit["id"].clone();
    shown["card"]["start_sample_48k"] = 96000.into();
    shown["card"]["origin"] = edit["origin"].clone();
    shown["card"]["reply"] = true.into();
    assert_eq!(tick(&mut d, &shown, false)[0]["command"], "renew_card");
    assert!(d.sources[&1].inbox.pending.iter().any(|r| r.screen_reply));
    accept(&mut d, 1, Event::Remove("private-match".into()));
    assert_eq!(
        tick(&mut d, &shown, false)[0],
        json!({"command":"hide_card","id":edit["id"]})
    );
    accept(&mut d, 1, message("cooldown", "new", "橘子"));
    assert!(tick(&mut d, &s, false).is_empty());
    let active = d.keywords.active.as_mut().unwrap();
    active.last = None;
    active.eligible_since_ms = 0;
    assert!(tick(&mut d, &s, false).is_empty());
    accept(&mut d, 1, message("again", "x", "橘子"));
    assert!(tick(&mut d, &s, false).is_empty());
    accept(&mut d, 1, message("next", "z", "橘子"));
    assert_eq!(
        tick(&mut d, &s, false)[0]["edit"]["spec"]["reply"]["title"],
        "主播回复"
    );
}

#[test]
fn keyword_count_limit_and_missing_ack_end_approval_without_a_retry() {
    for timeout in [false, true] {
        let (mut d, mut s, _tx) = setup();
        let cards = cards();
        let mut sel = select(&cards);
        sel.limits.attempts = if timeout { 2 } else { 1 };
        approve(&mut d, &s, &sel, &cards);
        accept(&mut d, 1, message("first", "a", "橘子"));
        let issued = tick(&mut d, &s, false);
        let id = &issued[0]["edit"]["id"];
        let armed = d.keywords.active.as_mut().unwrap();
        assert!(armed.cooldown() > 0);
        if timeout {
            armed.lease.as_mut().unwrap().submitted -= Duration::from_secs(5);
            assert_eq!(
                tick(&mut d, &s, false),
                [json!({"command":"hide_card","id":id})]
            );
        } else {
            s["card"]["id"] = id.clone();
            assert_eq!(tick(&mut d, &s, false)[0]["command"], "renew_card");
            s["card"]["id"] = Value::Null;
            assert!(tick(&mut d, &s, false).is_empty());
        }
        assert!(d.keywords.active.is_none());
        accept(&mut d, 1, message("second", "b", "豆豆"));
        assert!(tick(&mut d, &s, false).is_empty());
    }
}

#[test]
fn keyword_authority_expires_without_rearming_and_withdraws_only_its_own_id() {
    for cause in [
        "standby",
        "session",
        "scene",
        "playlist",
        "reconnect",
        "feed",
        "expired",
        "stop",
    ] {
        let (mut d, mut s, _tx) = setup();
        let cards = cards();
        approve(&mut d, &s, &select(&cards), &cards);
        accept(&mut d, 1, message("match", "x", "豆豆"));
        let sent = tick(&mut d, &s, false);
        let id = &sent[0]["edit"]["id"];
        match cause {
            "standby" => s["standby"]["revision"] = 4.into(),
            "session" => s["session_id"] = "other".into(),
            "scene" => s["scene"]["version"] = 7.into(),
            "playlist" => s["scene"]["playlist"] = json!({"active":true}),
            "reconnect" => s["destinations"][0]["connection"] = 23.into(),
            "feed" => d.sources.get_mut(&1).unwrap().poll_epoch += 1,
            "expired" => d.keywords.active.as_mut().unwrap().started -= Duration::from_secs(601),
            _ => {}
        }
        let mut actions = vec![];
        d.keywords
            .tick(&mut d.sources, &s, cause == "stop", false, &mut |cmd| {
                actions.push(cmd);
                true
            });
        assert_eq!(actions, [json!({"command":"hide_card","id":id})], "{cause}");
        assert!(d.keywords.active.is_none());
    }
}

fn enable_presenter(s: &mut Value) {
    s["card"]["keyword_gesture_version"] = 1.into();
    s["gesture"] = json!({"revision":4,"greet_ms":1200,"blink":true,"pending":false,"last":null});
    s["handoff"] = json!({"human":false,"pending":false,"revision":5});
    s["scene"]["host_present"] = true.into();
    s["scene"]["renderer_pid"] = 18.into();
}

#[test]
fn keyword_actions_are_opt_in_and_bound_to_the_reviewed_presenter() {
    let (mut d, mut s, _tx) = setup();
    let library = cards();
    let mut sel = select(&library);
    let key = library.rows()[0].0;
    sel.reactions.insert(key, Action::Greet);
    assert!(sel.plan(&d.sources, &s, &library).is_err());
    enable_presenter(&mut s);
    let plan = sel.plan(&d.sources, &s, &library).unwrap();
    assert_eq!(plan.rules[0].action, Some(Action::Greet));
    assert_eq!(plan.rules[1].action, None);
    sel.reactions.insert(key, Action::Stop);
    assert!(sel.plan(&d.sources, &s, &library).is_err());
    sel.reactions.insert(key, Action::Blink);
    assert!(plan != sel.plan(&d.sources, &s, &library).unwrap());
    for change in ["host", "actor", "worker", "ability", "takeover"] {
        approve(&mut d, &s, &sel, &library);
        let mut other = s.clone();
        match change {
            "host" => other["handoff"]["revision"] = 7.into(),
            "actor" => other["scene"]["renderer_pid"] = 20.into(),
            "worker" => other["card"]["keyword_gesture_version"] = Value::Null,
            "ability" => other["gesture"]["blink"] = false.into(),
            _ => other["handoff"]["human"] = true.into(),
        }
        assert!(tick(&mut d, &other, false).is_empty());
        assert!(d.keywords.active.is_none());
    }
}

#[test]
fn keyword_gesture_is_one_atomic_edit_and_busy_actions_leave_text_only() {
    for busy in [true, false] {
        let (mut d, mut s, _tx) = setup();
        enable_presenter(&mut s);
        let library = cards();
        let mut selection = select(&library);
        selection
            .reactions
            .insert(library.rows()[1].0, Action::Blink);
        approve(&mut d, &s, &selection, &library);
        s["gesture"]["revision"] = 8.into();
        s["gesture"]["pending"] = busy.into();
        accept(&mut d, 1, message("private-event", "viewer", "豆豆"));
        let sent = tick(&mut d, &s, false);
        assert_eq!(sent.len(), 1);
        let edit = &sent[0]["edit"];
        assert_eq!(edit["keyword_reply"], true);
        assert!(edit["spec"]["ticker"].is_object());
        if busy {
            assert!(edit.get("keyword_gesture").is_none());
        } else {
            assert_eq!(
                edit["keyword_gesture"],
                json!({"revision":8,"action":"blink"})
            );
        }
        assert!(!edit.to_string().contains("private"));
        assert!(edit["read_aloud"].is_null());
    }
}

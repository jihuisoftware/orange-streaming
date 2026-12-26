use super::*;
use crate::production::{
    Destination, Platform,
    chat::{Desk, Inbox, Update, collector::Feed, now},
};
use orange_youtube::{Event, Page};
use serde_json::json;
use tokio::sync::mpsc;

fn comment(id: &str, user: &str, question: &str) -> Event {
    Event::Text {
        id: id.into(),
        author_id: user.into(),
        author: "private-name".into(),
        text: question.into(),
        at: chrono::Utc::now(),
    }
}

#[test]
fn repeated_messages_from_one_account_cannot_evict_a_question_or_reappear_after_reconnect() {
    let mut inbox = Inbox::default();
    let at = now();
    inbox.room = "a".into();
    let mut events = vec![comment("first", "other", "hello")];
    events.extend((0..100).map(|i| comment(&format!("id-{i}"), "same", "spam")));
    inbox.apply(events, at - 1, at);
    assert_eq!(inbox.pace.limited, 97);
    assert_eq!(inbox.pending.len(), 4);
    assert_eq!(inbox.pending[0].text, "hello");
    inbox.clear();
    inbox.apply(
        vec![comment("still-limited", "same", "spam")],
        at - 1,
        at + 9,
    );
    assert!(inbox.pending.is_empty());
    inbox.room = "b".into();
    inbox.apply(
        vec![comment("still-limited", "same", "separate")],
        at - 1,
        at + 9,
    );
    assert_eq!(inbox.pending[0].text, "separate");
    inbox.room = "a".into();
    inbox.apply(
        vec![
            comment("id-12", "same", "replayed"),
            comment("new", "same", "fresh"),
        ],
        at - 1,
        at + 10,
    );
    assert_eq!(inbox.pending.len(), 2);
    assert_eq!(inbox.pending[1].text, "fresh");
    assert_eq!(inbox.pace.limited, 98);
}

#[test]
fn a_vote_and_a_removal_are_still_processed_when_the_author_is_throttled() {
    let mut inbox = Inbox::default();
    let at = now();
    inbox.start_poll(at * 1000 - 1000, at * 1000 + 60000, 2);
    inbox.apply(
        (0..4)
            .map(|i| comment(&i.to_string(), "a", "note"))
            .collect(),
        at - 1,
        at,
    );
    assert_eq!(inbox.pace.limited, 1);
    inbox.choose(0, 8);
    inbox.apply(
        vec![comment("vote", "a", "2"), Event::Remove("0".into())],
        at - 1,
        at,
    );
    assert_eq!(inbox.totals().unwrap(), [0, 1]);
    assert_eq!(inbox.withdraw, Some(8));
    inbox.apply(vec![Event::Remove("vote".into())], at - 1, at);
    assert_eq!(inbox.totals().unwrap(), [0, 0]);
}

#[test]
fn keep_questions_and_unapproved_material_out_of_a_manual_request() {
    let mut desk = Desk::new(
        &[Destination {
            platform: Platform::Youtube,
            ..Default::default()
        }],
        36,
    );
    let mut s = json!({"destinations":[{"destination":"target-1","enabled":true,"state":"sending","connection":27,"progress_age_ms":182}]});
    let (tx, rx) = mpsc::channel(8);
    let src = desk.sources.get_mut(&1).unwrap();
    src.video = "private-room".into();
    src.connect(Feed::new(rx).0);
    let question = "private-question 这只小橘猫几岁了？";
    tx.try_send(Update::Page(Page {
        channel: "channel".into(),
        chat: "private-room".into(),
        next: None,
        wait_ms: 1000,
        ended: false,
        events: vec![comment("private-message", "private-author", question)],
    }))
    .unwrap();
    desk.poll(&s, false, |_| panic!());
    let cards = [
        Card {
            code: "dog".into(),
            title: "小狗".into(),
            facts: "dog".into(),
            approved: true,
            ..Default::default()
        },
        Card {
            code: "secret".into(),
            title: "小橘猫".into(),
            facts: "private-facts".into(),
            script: "private-script".into(),
            approved: false,
            ..Default::default()
        },
        Card {
            code: "cat-private".into(),
            title: "橘子".into(),
            aliases: "小橘猫".into(),
            facts: "两岁".into(),
            script: "橘子今年两岁。".into(),
            approved: true,
            ..Default::default()
        },
    ];
    desk.bind_materials(&cards);
    let id = desk.rows()[0].0;
    assert!(
        desk.select_answer(
            id,
            &s,
            3,
            crate::production::chat::AnswerMode::Operator,
            |_| panic!("old worker")
        )
        .is_err()
    );
    s["manual_answer_version"] = 1.into();
    assert!(
        desk.select_answer(
            id,
            &s,
            3,
            crate::production::chat::AnswerMode::Operator,
            |_| false
        )
        .is_err()
    );
    assert!(desk.manual.is_none());
    assert_eq!(desk.rows().len(), 1);
    let mut cmd = Value::Null;
    desk.select_answer(
        id,
        &s,
        3,
        crate::production::chat::AnswerMode::Operator,
        |v| {
            cmd = v;
            true
        },
    )
    .unwrap();
    assert_eq!(cmd["command"], "prepare_answer");
    assert_eq!(
        cmd["comment"],
        json!({"number":37,"target":1,"connection":27})
    );
    assert_eq!(cmd.as_object().unwrap().len(), 4);
    assert!(
        cmd["model"].is_null() && cmd["question"].is_null() && !cmd.to_string().contains("private")
    );
    s["cue"] = json!({"state":"awaiting_review","manual":true,"comment":cmd["comment"]});
    desk.poll(&s, false, |_| panic!());
    let held = desk.manual.as_ref().unwrap();
    assert_eq!(held.question, question);
    assert_eq!(desk.library.cards.len(), 2);
    assert_eq!(held.matches, ["cat-private"]);
    assert_eq!(desk.library.cards[1].script, "橘子今年两岁。");
    assert!(held.matches(&s["cue"]));
    s["destinations"][0]["connection"] = 28.into();
    desk.poll(&s, false, |_| true);
    assert!(desk.manual.is_none());
    assert_eq!(desk.number, 37);
}

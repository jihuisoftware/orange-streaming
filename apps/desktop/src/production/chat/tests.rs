use super::*;
mod contract;
mod multiple;
mod studio;
use serde_json::Value;
pub(super) fn text(id: &str, author: &str, body: &str) -> Value {
    json!({"id":id,"snippet":{"type":"textMessageEvent","liveChatId":"fixture-chat",
        "publishedAt":timestamp(),"authorChannelId":author,"textMessageDetails":{"messageText":body}},"authorDetails":{"displayName":"观众"}})
}
fn timestamp() -> String {
    // Avoid depending on the local timezone when building test pages.
    let date = chrono::Utc::now();
    date.to_rfc3339()
}
pub(super) fn page(items: Vec<Value>) -> orange_youtube::Page {
    orange_youtube::parse(
        json!({"items":items,"nextPageToken":"cursor","pollingIntervalMillis":1250}),
        "studio".into(),
        "fixture-chat".into(),
    )
    .unwrap()
}
#[test]
fn duplicates_deletion_and_bans_do_not_reappear_on_page_replay() {
    let mut inbox = Inbox::default();
    let a = text("one", "first", "商品颜色");
    let b = text("two", "second", "物流");
    let t = now();
    inbox.apply(page(vec![a.clone(), a.clone(), b.clone()]).events, t - 1, t);
    assert_eq!(inbox.pending.len(), 2);
    inbox.choose(0, 1);
    let deletion = json!({"id":"one","snippet":{"type":"tombstone","liveChatId":"fixture-chat"}});
    let ban = json!({"snippet":{"type":"userBannedEvent","liveChatId":"fixture-chat","publishedAt":timestamp(),"userBannedDetails":{"banType":"permanent","bannedUserDetails":{"channelId":"second"}}}});
    inbox.apply(
        page(vec![
            deletion,
            ban,
            a,
            b,
            text("three", "second", "再次发送"),
        ])
        .events,
        t - 1,
        t,
    );
    assert!(inbox.withdraw.is_some());
    assert!(inbox.pending.is_empty());
    assert_eq!(inbox.accepted, 2);
}
#[test]
fn bounded_queue_expires_and_rejects_messages_before_the_show() {
    let mut inbox = Inbox::default();
    let t = now();
    // Exercise the absolute queue bound independently of the author limit.
    inbox.pace.enabled = false;
    let entries = (0..100)
        .map(|i| text(&format!("id-{i}"), "a", "测试"))
        .collect();
    inbox.apply(page(entries).events, t - 1, t);
    assert_eq!(inbox.pending.len(), 80);
    assert_eq!(inbox.discarded, 20);
    inbox.expire(t + 605);
    assert!(inbox.pending.is_empty());
    inbox.apply(page(vec![text("new", "user", "测试")]).events, t + 60, t);
    assert!(inbox.pending.is_empty());
}

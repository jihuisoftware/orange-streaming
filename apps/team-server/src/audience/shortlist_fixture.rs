//! Feed synthetic pages through the production lease, collector commit,
//! moderation and cleanup paths. The parent owns a disposable cluster.
use super::*;
use chrono::Utc;

#[tokio::test]
#[ignore = "started only by the isolated shortlist tenancy exercise"]
async fn shortlist_collector_page() {
    let dsn = std::env::var("ORANGE_DATABASE_URL").unwrap();
    assert!(dsn.starts_with("postgresql://studio:") && dsn.contains("@127.0.0.1:"));
    let pool = crate::store::open(&dsn).await.unwrap();
    let src = Source {
        team: std::env::var("ORANGE_CHAT_TEAM").unwrap().parse().unwrap(),
        show: std::env::var("ORANGE_CHAT_SHOW").unwrap().parse().unwrap(),
        video: "fixture_123".into(),
    };
    let phase = std::env::var("ORANGE_CHAT_PHASE").unwrap();
    let msg = |n| Event::Text {
        id: format!("q{n}"),
        author_id: format!("a{n}"),
        author: format!("private-author-{n}"),
        text: format!("private-question-{n}"),
        at: Utc::now(),
    };
    let events = match phase.as_str() {
        "initial" => (0..4).map(msg).collect(),
        "traffic" => (0..124).map(msg).collect(),
        "withdraw" => vec![
            Event::Remove("q0".into()),
            Event::Ban {
                author_id: "a1".into(),
                at: Utc::now(),
                seconds: None,
            },
            msg(0),
            msg(1),
        ],
        "selected" => vec![Event::Remove("q2".into()), msg(2)],
        "maintain" => {
            maintain(&pool).await.unwrap();
            return;
        }
        _ => panic!("unknown phase"),
    };
    let Poll::Ready(lease) = lease(&pool, &src).await.unwrap() else {
        panic!("missing collector lease")
    };
    commit(
        &pool,
        &src,
        &lease,
        Ok(Page {
            channel: "sample".into(),
            chat: "demo".into(),
            next: Some("cursor".into()),
            wait_ms: 0,
            ended: false,
            events,
        }),
    )
    .await
    .unwrap();
}

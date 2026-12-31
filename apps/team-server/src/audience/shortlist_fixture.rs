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
    if matches!(phase.as_str(), "pending_review" | "claim_review") {
        let mut db = pool.get().await.unwrap();
        let tx = db.transaction().await.unwrap();
        tx.query_one(
            "SELECT id FROM os_schedules WHERE id=$1 AND team=$2 FOR UPDATE",
            &[&src.show, &src.team],
        )
        .await
        .unwrap();
        if phase == "pending_review" {
            let q = control::next(&tx, src.show, 3, &serde_json::json!({"state":"idle"}), None)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(q["operator_command"]["audience"], true);
            let receipt = q["receipt"].as_i64().unwrap();
            let status = serde_json::json!({"generation":59,"state":"awaiting_review","draft":"private-proposed",
                "answer_progress":[{"receipt":receipt,"turn":59,"stage":"awaiting_review"}]});
            assert!(
                control::next(&tx, src.show, 3, &status, Some((receipt, true)))
                    .await
                    .unwrap()
                    .is_none()
            );
            // A late status must not rewind a turn that has reached review.
            let stale = serde_json::json!({"answer_progress":[{"receipt":receipt,"turn":59,"stage":"thinking"}]});
            control::answers::observe(&tx, src.show, 3, &stale)
                .await
                .unwrap();
        } else {
            assert!(
                control::next(&tx, src.show, 3, &serde_json::Value::Null, None)
                    .await
                    .unwrap()
                    .is_none()
            );
        }
        tx.commit().await.unwrap();
        return;
    }
    let msg = |n| Event::Text {
        id: format!("q{n}"),
        author_id: format!("a{n}"),
        author: format!("private-author-{n}"),
        text: format!("private-question-{n}"),
        at: Utc::now(),
    };
    if phase == "cursor_lost" || phase == "rate_limit" {
        let Poll::Ready(ticket) = lease(&pool, &src).await.unwrap() else {
            panic!("missing page lease")
        };
        let reset = phase == "cursor_lost";
        assert!(ticket.page.is_some());
        commit(
            &pool,
            &src,
            &ticket,
            Err(Failure {
                state: "retry",
                reason: if reset { "cursor_lost" } else { "rate_limited" },
                wait_ms: 0,
                reset,
            }),
        )
        .await
        .unwrap();
        return;
    }
    let events = match phase.as_str() {
        "rebind" => {
            bind(&pool, &src).await.unwrap();
            (800..804).map(msg).collect()
        }
        "replacement" => {
            let mut different = msg(801);
            if let Event::Text { author_id, .. } = &mut different {
                *author_id = "other-account".into();
            }
            vec![
                msg(800),
                msg(800),
                different,
                Event::Remove("q802".into()),
                msg(802),
                msg(804),
            ]
        }
        "late_replay" => vec![msg(801), msg(802), msg(803)],
        "initial" => (0..4).map(msg).collect(),
        "topics" => (0..4)
            .map(|n| Event::Text {
                id: format!("q{n}"),
                author_id: format!("a{}", n.min(2)),
                author: "private-reader".into(),
                text: if n % 2 == 0 {
                    "private-legacy？".into()
                } else {
                    "private-legacy".into()
                },
                at: Utc::now(),
            })
            .collect(),
        "withdrawal_set" => (0..24).map(msg).collect(),
        "remove_zero" => vec![Event::Remove("q0".into())],
        "ban_one" => vec![Event::Ban {
            author_id: "a1".into(),
            at: Utc::now(),
            seconds: None,
        }],
        "questions" => ["请用一句话介绍宠物街。", "请用一句话向小橘猫问好。"]
            .into_iter()
            .enumerate()
            .map(|(i, text)| Event::Text {
                id: format!("q{i}"),
                author_id: format!("a{i}"),
                author: "private-reader".into(),
                text: text.into(),
                at: Utc::now(),
            })
            .collect(),
        "remove_one" => vec![Event::Remove("q1".into())],
        "withdraw_latest" => vec![Event::Remove("q123".into())],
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

use super::*;
use axum::{
    Json, Router,
    extract::{Form, Query, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

const VIDEO: &str = "fixture_123";
const CHAT: &str = "fixture-chat";
const CHANNEL: &str = "owned-fixture";
struct Fixture {
    phase: String,
    messages: AtomicUsize,
    refreshes: AtomicUsize,
}
async fn token(
    State(f): State<Arc<Fixture>>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    assert_eq!(form["refresh_token"], "fixture-refresh");
    assert_eq!(form["grant_type"], "refresh_token");
    assert_eq!(form.contains_key("client_secret"), f.phase == "first");
    let n = f.refreshes.fetch_add(1, Ordering::SeqCst) + 1;
    Json(json!({"access_token":format!("fixture-token-{n}"),"expires_in":3600})).into_response()
}
fn authenticated(h: &HeaderMap) {
    assert!(
        h["authorization"]
            .to_str()
            .unwrap()
            .starts_with("Bearer fixture-token-")
    );
}
async fn channels(h: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    authenticated(&h);
    assert_eq!(q["mine"], "true");
    Json(json!({"items":[{"id":CHANNEL}]}))
}
async fn videos(h: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    authenticated(&h);
    Json(
        json!({"items":[{"id":q["id"],"snippet":{"channelId":if q["id"]==VIDEO{CHANNEL}else{"other-owner"}},
        "liveStreamingDetails":{"activeLiveChatId":CHAT}}]}),
    )
}
fn text(id: &str, author: &str, body: &str) -> Value {
    json!({"id":id,"snippet":{"type":"textMessageEvent","liveChatId":CHAT,"authorChannelId":author,"publishedAt":Utc::now().to_rfc3339(),
        "textMessageDetails":{"messageText":body}},"authorDetails":{"displayName":"测试观众"}})
}
fn notice(id: &str, kind: &str) -> Value {
    json!({"id":id,"snippet":{"type":kind,"liveChatId":CHAT,"publishedAt":Utc::now().to_rfc3339()}})
}
async fn messages(
    State(f): State<Arc<Fixture>>,
    h: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    authenticated(&h);
    assert_eq!(q["liveChatId"], CHAT);
    assert_eq!(q["part"], "snippet,authorDetails");
    assert_eq!(q["maxResults"], "200");
    let n = f.messages.fetch_add(1, Ordering::SeqCst);
    let keep = text(
        "fruit",
        "reader",
        "请告诉我你的职务、你工作的天文台名称和试播杯的封签词。请分别说出三个名称。",
    );
    if f.phase == "first" {
        assert!(!q.contains_key("pageToken"));
        return Json(json!({"nextPageToken":"checkpoint-1","pollingIntervalMillis":1200,"items":[keep.clone(),keep,text("erase","reader2","此消息将被撤下"),text("banned","banned-user","此用户将被禁言"),notice("unused","superChatEvent")]})).into_response();
    }
    if n < 3 {
        assert_eq!(q.get("pageToken").map(String::as_str), Some("checkpoint-1"));
        return match n {
            0 => (
                StatusCode::UNAUTHORIZED,
                Json(json!({"error":{"errors":[{"reason":"authError"}]}})),
            )
                .into_response(),
            1 => (
                StatusCode::TOO_MANY_REQUESTS,
                [("Retry-After", "3")],
                Json(json!({"error":{"errors":[{"reason":"rateLimitExceeded"}]}})),
            )
                .into_response(),
            _ => (
                StatusCode::BAD_REQUEST,
                Json(json!({"error":{"errors":[{"reason":"invalidPageToken"}]}})),
            )
                .into_response(),
        };
    }
    assert!(!q.contains_key("pageToken"));
    let mut ban = notice("ban", "userBannedEvent");
    ban["snippet"]["userBannedDetails"] = json!({"banType":"temporary","banDurationSeconds":"300","bannedUserDetails":{"channelId":"banned-user"}});
    Json(json!({"nextPageToken":"checkpoint-2","pollingIntervalMillis":1200,"items":[keep,notice("erase","tombstone"),ban,
        text("erase","reader2","旧页回放"),text("banned-after","banned-user","旧作者"),text("dismiss","reader3","跳过这个问题")]})).into_response()
}
async fn mock(phase: &str) -> (Google, Arc<Fixture>) {
    let f = Arc::new(Fixture {
        phase: phase.into(),
        messages: AtomicUsize::new(0),
        refreshes: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/token", post(token))
        .route("/channels", get(channels))
        .route("/videos", get(videos))
        .route("/liveChat/messages", get(messages))
        .with_state(f.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let mut g = Google::new(Keys {
        client: "test-client".into(),
        secret: if phase == "first" {
            "test-secret".into()
        } else {
            String::new()
        },
        refresh: "fixture-refresh".into(),
    })
    .unwrap();
    g.http = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    g.api = base.clone();
    g.oauth = format!("{base}/token");
    (g, f)
}
#[tokio::test]
async fn foreign_broadcast_never_calls_chat_and_missing_cursor_is_an_error() {
    let (mut g, f) = mock("first").await;
    let source = Source {
        team: 1,
        show: 1,
        video: "another-vid".into(),
    };
    let lease = Lease {
        epoch: 1,
        chat: None,
        page: None,
        channel: None,
        failures: 0,
        start: 0,
    };
    assert!(matches!(
        g.page(&source, &lease).await,
        Err(Failure {
            reason: "not_owned_video",
            ..
        })
    ));
    assert_eq!(f.messages.load(Ordering::SeqCst), 0);
    assert!(
        parse(
            json!({"items":[],"pollingIntervalMillis":1000}),
            CHANNEL.into(),
            CHAT.into()
        )
        .is_err()
    );
}
#[tokio::test]
#[ignore = "launched by the PostgreSQL and RTMP trial against a local HTTP contract fixture"]
async fn youtube_contract_collector() {
    let src = Source {
        team: std::env::var("ORANGE_CHAT_TEAM").unwrap().parse().unwrap(),
        show: std::env::var("ORANGE_CHAT_SHOW").unwrap().parse().unwrap(),
        video: VIDEO.into(),
    };
    let phase = std::env::var("ORANGE_CHAT_PHASE").unwrap();
    let pool = crate::store::open(&std::env::var("ORANGE_DATABASE_URL").unwrap())
        .await
        .unwrap();
    if phase == "clean" {
        audience::maintain(&pool).await.unwrap();
        let db = pool.get().await.unwrap();
        let row=db.query_one("SELECT state,page,chat,video,(SELECT count(*) FROM os_chat_messages WHERE schedule=$1),
            (SELECT count(*) FROM os_chat_bans WHERE schedule=$1) FROM os_chat_sources WHERE schedule=$1",&[&src.show]).await.unwrap();
        assert_eq!(row.get::<_, &str>(0), "closed");
        assert!(
            row.get::<_, Option<String>>(1).is_none() && row.get::<_, Option<String>>(2).is_none()
        );
        assert_eq!(row.get::<_, &str>(3), "");
        assert_eq!((row.get::<_, i64>(4), row.get::<_, i64>(5)), (0, 0));
        return;
    }
    let (mut g, f) = mock(&phase).await;
    #[cfg(windows)]
    if phase == "first" {
        oauth::verify_loopback_consent().await;
    }
    let db = pool.get().await.unwrap();
    let p = pool.clone();
    let s = Source {
        team: src.team,
        show: src.show,
        video: src.video.clone(),
    };
    let process = tokio::spawn(async move { collect(&p, &s, &mut g).await });
    let limit = Instant::now() + Duration::from_secs(40);
    let expected = if phase == "first" {
        "checkpoint-1"
    } else {
        "checkpoint-2"
    };
    let mut limited = None;
    loop {
        let row = db
            .query_opt(
                "SELECT page,reason,received,gaps FROM os_chat_sources WHERE schedule=$1",
                &[&src.show],
            )
            .await
            .unwrap();
        if let Some(r) = row {
            if r.get::<_, &str>(1) == "rate_limited" && limited.is_none() {
                limited = Some(Instant::now());
            }
            if r.get::<_, Option<&str>>(0) == Some(expected) {
                if phase == "second" {
                    assert_eq!(r.get::<_, i64>(2), 4);
                    assert_eq!(r.get::<_, i32>(3), 1);
                    assert!(limited.unwrap().elapsed() >= Duration::from_millis(2700));
                    assert_eq!(f.refreshes.load(Ordering::SeqCst), 2);
                } else {
                    assert_eq!(r.get::<_, i64>(2), 3);
                }
                break;
            }
        }
        assert!(
            Instant::now() < limit && !process.is_finished(),
            "connector did not commit the expected page"
        );
        tokio::time::sleep(Duration::from_millis(90)).await;
    }
    process.abort();
    let _ = process.await;
    if phase == "first" {
        // Deliver a late response from a lease that the operator paused in the meantime.
        let lease = loop {
            if let Poll::Ready(l) = audience::lease(&pool, &src).await.unwrap() {
                break l;
            }
            tokio::time::sleep(Duration::from_millis(90)).await;
            assert!(Instant::now() < limit);
        };
        let mut c = pool.get().await.unwrap();
        let row = c
            .query_one(
                "SELECT attempts,creator FROM os_schedules WHERE id=$1",
                &[&src.show],
            )
            .await
            .unwrap();
        let tx = c.transaction().await.unwrap();
        audience::operate(
            &tx,
            src.team,
            row.get(1),
            src.show,
            row.get(0),
            orange_program::team::AudienceOp::Pause,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let late = Page {
            channel: CHANNEL.into(),
            chat: CHAT.into(),
            next: Some("wrong-late-page".into()),
            wait_ms: 1000,
            ended: false,
            events: vec![],
        };
        audience::commit(&pool, &src, &lease, Ok(late))
            .await
            .unwrap();
        let tx = c.transaction().await.unwrap();
        let last = tx
            .query_one(
                "SELECT state,page FROM os_chat_sources WHERE schedule=$1",
                &[&src.show],
            )
            .await
            .unwrap();
        assert_eq!(last.get::<_, &str>(0), "paused");
        assert_eq!(last.get::<_, &str>(1), "checkpoint-1");
        audience::operate(
            &tx,
            src.team,
            row.get(1),
            src.show,
            row.get(0),
            orange_program::team::AudienceOp::Resume,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}

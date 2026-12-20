//! Local Google API stand-in, fixed to 127.0.0.1 and fictitious credentials.
use super::{text, timestamp};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};

pub(super) const VIDEO: &str = "example_123";
#[derive(Default)]
pub(super) struct Flags {
    pub deleted: AtomicBool,
    pub revoked: AtomicBool,
    pub refreshes: AtomicUsize,
    pub pages: AtomicUsize,
    pub faults: bool,
}
async fn messages(
    State(f): State<Arc<Flags>>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    assert_eq!(headers["authorization"], "Bearer test-access");
    assert_eq!(q["liveChatId"], "fixture-chat");
    let n = f.pages.fetch_add(1, SeqCst);
    if f.revoked.load(SeqCst) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error":"authorization_required"})),
        )
            .into_response();
    }
    if f.faults {
        match n {
            0 => {
                return (StatusCode::UNAUTHORIZED, Json(json!({"error":"expired"})))
                    .into_response();
            }
            1 => {
                return (
                    StatusCode::TOO_MANY_REQUESTS,
                    [("Retry-After", "3")],
                    Json(json!({"error":"busy"})),
                )
                    .into_response();
            }
            3 => {
                assert_eq!(q["pageToken"], "cursor");
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"error":{"errors":[{"reason":"invalidPageToken"}]}})),
                )
                    .into_response();
            }
            4 => assert!(!q.contains_key("pageToken")),
            _ => {}
        }
    }
    let question = text(
        "private-source-id",
        "author-private",
        "试播杯是什么颜色？请用一句话回答。",
    );
    let mut events = if n == 0 || f.faults {
        vec![
            question.clone(),
            question.clone(),
            text("second", "author-b", "请说出试播杯的颜色。"),
            text("erase", "author-c", "需要删除的内容"),
            text("muted", "ban-id", "不应出现的内容"),
            json!({"id":"erase","snippet":{"type":"tombstone","liveChatId":"fixture-chat"}}),
            json!({"snippet":{"type":"userBannedEvent","liveChatId":"fixture-chat","publishedAt":timestamp(),
            "userBannedDetails":{"banType":"temporary","banDurationSeconds":"180","bannedUserDetails":{"channelId":"ban-id"}}}}),
        ]
    } else {
        vec![question]
    };
    if f.deleted.load(SeqCst) {
        events.push(
            json!({"snippet":{"type":"messageDeletedEvent","liveChatId":"fixture-chat",
            "messageDeletedDetails":{"deletedMessageId":"private-source-id"}}}),
        );
    }
    Json(json!({"nextPageToken":"cursor","pollingIntervalMillis":1000,"items":events}))
        .into_response()
}

pub(super) struct Service {
    pub flags: Arc<Flags>,
    pub port: u16,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.stop.take().unwrap().send(());
        let _ = self.thread.take().unwrap().join();
    }
}
impl Service {
    pub fn new(faults: bool) -> Self {
        let flags = Arc::new(Flags {
            faults,
            ..Default::default()
        });
        let f = flags.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let (stop, end) = tokio::sync::oneshot::channel();
        let thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move{
                let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                tx.send(listener.local_addr().unwrap().port()).unwrap();
                let app=Router::new()
                .route("/token",post(|State(f):State<Arc<Flags>>|async move{
                    f.refreshes.fetch_add(1,SeqCst);
                    Json(json!({"access_token":"test-access","expires_in":3600}))
                }))
                .route("/channels",get(||async{Json(json!({"items":[{"id":"ours"}]}))}))
                .route("/videos",get(||async{Json(json!({"items":[{"id":VIDEO,"snippet":{"channelId":"ours"},"liveStreamingDetails":{"activeLiveChatId":"fixture-chat"}}]}))}))
                .route("/liveChat/messages",get(messages)).with_state(f);
                tokio::select!{_ = end=>{},_ = async{axum::serve(listener,app).await.unwrap();}=>{}}
            })
        });
        let port = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        Self {
            flags,
            port,
            stop: Some(stop),
            thread: Some(thread),
        }
    }
    pub fn subscribe(&self) -> super::Feed {
        let port = self.port;
        super::collector::start(VIDEO.into(), Default::default(), move || {
            Ok(orange_youtube::Google::fixture(port, false))
        })
        .unwrap()
    }
}

#[test]
#[ignore = "controlled HTTP fixture, includes real retry delays"]
fn refresh_limit_cursor_loss_and_revocation() {
    use super::{Desk, Update};
    use std::time::Instant;
    let fixture = Service::new(true);
    let mut desk = Desk::default();
    let mut rx = fixture.subscribe();
    let end = Instant::now() + Duration::from_secs(25);
    let mut retries = 0;
    let mut backoff = None;
    let mut received = false;
    loop {
        assert!(Instant::now() < end, "test collector timed out");
        let Ok(update) = rx.try_recv() else {
            std::thread::sleep(Duration::from_millis(15));
            continue;
        };
        if let Some((start, ms)) = backoff.take() {
            assert!(
                Instant::now().duration_since(start) + Duration::from_millis(100)
                    >= Duration::from_millis(ms)
            );
        }
        match &update {
            Update::Retry(_, ms, _) => {
                retries += 1;
                backoff = Some((Instant::now(), *ms));
            }
            Update::Page(_) => received = true,
            Update::Twitch(_) => panic!("unexpected provider"),
            Update::Stop(_) => {
                desk.apply(update);
                break;
            }
        }
        desk.apply(update);
        if received {
            assert_eq!(desk.inbox.pending.len(), 2);
        }
        if received && fixture.flags.pages.load(SeqCst) >= 5 {
            assert_eq!(desk.inbox.gaps, 1);
            fixture.flags.revoked.store(true, SeqCst);
        }
    }
    assert_eq!(retries, 3);
    assert_eq!(fixture.flags.refreshes.load(SeqCst), 2);
    assert_eq!(desk.inbox.accepted, 2);
    assert!(desk.inbox.pending.is_empty());
    assert!(desk.status.contains("授权"));
}

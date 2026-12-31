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
    pub lookups: AtomicUsize,
    pub waiting: AtomicBool,
    pub ended: AtomicBool,
    limited: AtomicBool,
    pub faults: bool,
}
async fn videos(
    State(f): State<Arc<Flags>>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    assert_eq!(headers["authorization"], "Bearer test-access");
    assert_eq!(q["id"], VIDEO);
    assert_eq!(q["part"], "snippet,liveStreamingDetails");
    let waiting = f.waiting.load(SeqCst);
    if q.contains_key("fields") {
        f.lookups.fetch_add(1, SeqCst);
        assert!(q["fields"].contains("liveBroadcastContent"));
        if f.ended.load(SeqCst) {
            return Json(json!({"items":[{"id":VIDEO,"snippet":{"channelId":"ours","liveBroadcastContent":"none"},
                "liveStreamingDetails":{"actualEndTime":timestamp()}}]})).into_response();
        }
        if f.limited.load(SeqCst) {
            while f.pages.load(SeqCst) < 2 {
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
            return (
                StatusCode::TOO_MANY_REQUESTS,
                [("Retry-After", "75")],
                Json(json!({"error":"busy"})),
            )
                .into_response();
        }
    }
    Json(
        json!({"items":[{"id":VIDEO,"snippet":{"channelId":"ours","liveBroadcastContent":if waiting{"upcoming"}else{"live"}},"liveStreamingDetails":if waiting{json!({})}else{json!({"activeLiveChatId":"fixture-chat"})}}]}),
    ).into_response()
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
                .route("/videos",get(videos))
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
fn slow_status_and_rate_limit_do_not_block_chat_or_moderation() {
    let fixture = Service::new(false);
    fixture.flags.limited.store(true, SeqCst);
    let mut feed = fixture.subscribe();
    let mut desk = super::Source::default();
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    loop {
        assert!(std::time::Instant::now() < deadline);
        if let Ok(update) = feed.try_recv() {
            desk.apply(update);
            if desk.inbox.pending.len() == 2 {
                desk.inbox.choose(0, 1);
                fixture.flags.deleted.store(true, SeqCst);
                assert!(feed.check.ask(1));
            }
        }
        feed.check.tick(Some(1));
        if desk.inbox.withdraw.is_some() && feed.check.current().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(desk.inbox.pending.len(), 1);
    assert_eq!(
        feed.check.current(),
        Some(super::status::Report::Limited(75))
    );
    assert!(!feed.check.ask(1));
    assert_eq!(fixture.flags.lookups.load(SeqCst), 1);
}
#[test]
fn status_button_requires_a_fresh_send_and_forgets_the_old_connection() {
    use eframe::egui;
    let service = Service::new(false);
    let mut feed = service.subscribe();
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while !matches!(feed.try_recv(), Ok(super::Update::Page(_))) {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(Duration::from_millis(15));
    }
    let ctx = egui::Context::default();
    let mut frame = |connection, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(350., 300.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| feed.check.show(ui, connection));
            },
        )
        .shapes
        .into_iter()
        .filter_map(|shape| match shape.shape {
            egui::Shape::Text(text) => Some((
                text.galley.job.text.clone(),
                text.visual_bounding_rect().center(),
            )),
            _ => None,
        })
        .collect::<HashMap<_, _>>()
    };
    let click = |pos, pressed| {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            },
        ]
    };
    frame(None, vec![]);
    let button = frame(None, vec![])["查询开播状态"];
    frame(None, click(button, true));
    frame(None, click(button, false));
    assert!(frame(Some(2), vec![]).contains_key("查询开播状态"));
    frame(Some(2), click(button, true));
    frame(Some(2), click(button, false));
    let live =
        |rows: &HashMap<String, egui::Pos2>| rows.keys().any(|s| s.contains("平台显示直播中"));
    while !live(&frame(Some(2), vec![])) {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(service.flags.lookups.load(SeqCst), 1);
    assert!(!live(&frame(Some(3), vec![])));
}

#[test]
fn owner_can_check_upcoming_video_before_chat_opens() {
    let fixture = Service::new(false);
    fixture.flags.waiting.store(true, SeqCst);
    let mut feed = fixture.subscribe();
    let deadline = std::time::Instant::now() + Duration::from_secs(7);
    while !matches!(
        feed.try_recv(),
        Ok(super::Update::Retry("awaiting_live_chat", _, _))
    ) {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(fixture.flags.lookups.load(SeqCst), 0);
    assert!(feed.check.ask(3));
    loop {
        feed.check.tick(Some(3));
        if let Some(value) = feed.check.current() {
            assert_eq!(
                value,
                super::status::Report::Broadcast(orange_youtube::broadcast::State::Upcoming)
            );
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(fixture.flags.lookups.load(SeqCst), 1);
    assert_eq!(fixture.flags.refreshes.load(SeqCst), 1);
    assert_eq!(fixture.flags.pages.load(SeqCst), 0);
}

#[test]
#[ignore = "controlled HTTP fixture, includes real retry delays"]
fn refresh_limit_cursor_loss_and_revocation() {
    use super::{Source, Update};
    use std::time::Instant;
    let fixture = Service::new(true);
    let mut desk = Source::default();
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
        let lost = matches!(update, Update::Retry(_, _, true));
        desk.apply(update);
        if lost {
            assert!(desk.inbox.pending.is_empty());
        } else if received {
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

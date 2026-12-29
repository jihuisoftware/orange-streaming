//! Localhost-only OAuth, Helix and EventSub contract. No channel credentials.
use super::super::Source;
use super::*;
use axum::{
    Form, Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
};
use tokio::net::TcpListener;
type FormData = Form<HashMap<String, String>>;

#[derive(Default)]
pub(in crate::production::chat) struct Signals {
    pub deleted: AtomicBool,
    pub revoked: AtomicBool,
    polls: AtomicUsize,
    validated: AtomicUsize,
    subscriptions: AtomicUsize,
    pub lookups: AtomicUsize,
    pub offline: AtomicBool,
    refreshed_lookup: AtomicBool,
    resumed: AtomicBool,
    restart: bool,
}

async fn device(Form(args): FormData) -> Json<Value> {
    assert_eq!(args["client_id"], "sampleapp");
    assert_eq!(args["scopes"], SCOPE);
    Json(
        json!({"device_code":"private-device","user_code":"ACTIVATE","expires_in":120,"interval":1}),
    )
}

async fn token(State(s): State<Arc<Signals>>, Form(args): FormData) -> (StatusCode, Json<Value>) {
    assert_eq!(args["client_id"], "sampleapp");
    assert!(!args.contains_key("client_secret"));
    let access = if args["grant_type"] == "refresh_token" {
        assert_eq!(args["refresh_token"], "private-refresh");
        "rotated"
    } else {
        assert_eq!(
            args["grant_type"],
            "urn:ietf:params:oauth:grant-type:device_code"
        );
        assert_eq!(args["device_code"], "private-device");
        assert_eq!(args["scopes"], SCOPE);
        if s.polls.fetch_add(1, SeqCst) == 0 {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"message":"authorization_pending"})),
            );
        }
        "test-access"
    };
    (
        StatusCode::OK,
        Json(
            json!({"token_type":"bearer","access_token":access,"refresh_token":"private-refresh"}),
        ),
    )
}

async fn validate(State(s): State<Arc<Signals>>, headers: HeaderMap) -> Json<Value> {
    let first = s.validated.fetch_add(1, SeqCst) == 0;
    assert_eq!(
        headers["authorization"],
        if first {
            "Bearer test-access"
        } else {
            "Bearer rotated"
        }
    );
    Json(
        json!({"user_id":"777","client_id":"sampleapp","login":"owner","scopes":[SCOPE],"expires_in":if first{121}else{3600}}),
    )
}

async fn streams(
    State(s): State<Arc<Signals>>,
    headers: HeaderMap,
    axum::extract::Query(query): axum::extract::Query<HashMap<String, String>>,
) -> Json<Value> {
    s.lookups.fetch_add(1, SeqCst);
    assert_eq!(headers["client-id"], "sampleapp");
    assert_eq!(query["user_id"], "777");
    assert_eq!(query.len(), 1);
    let key = headers["authorization"].to_str().unwrap();
    assert!(matches!(key, "Bearer test-access" | "Bearer rotated"));
    if key == "Bearer rotated" {
        s.refreshed_lookup.store(true, SeqCst);
    }
    if s.offline.load(SeqCst) {
        return Json(json!({"data":[]}));
    }
    Json(
        json!({"data":[{"id":"private-transmission","user_id":"777","user_login":"owner","type":"live"}]}),
    )
}
async fn subscribe(
    State(s): State<Arc<Signals>>,
    headers: HeaderMap,
    Json(mut request): Json<Value>,
) -> (StatusCode, Json<Value>) {
    assert_eq!(headers["client-id"], "sampleapp");
    let n = s.subscriptions.fetch_add(1, SeqCst);
    assert_eq!(
        headers["authorization"],
        if n < 4 {
            "Bearer test-access"
        } else {
            "Bearer rotated"
        }
    );
    assert_eq!(
        request["condition"],
        json!({"broadcaster_user_id":"777","user_id":"777"})
    );
    assert_eq!(request["transport"]["method"], "websocket");
    assert_eq!(
        request["transport"]["session_id"],
        if n < 4 { "original" } else { "reopened" }
    );
    let i = KINDS.iter().position(|k| *k == request["type"]).unwrap();
    request["id"] = json!(format!("sub-{i}"));
    request["status"] = json!("enabled");
    (StatusCode::ACCEPTED, Json(json!({"data":[request]})))
}

fn event(i: usize, id: &str, author: &str) -> Value {
    let kind = KINDS[i];
    let body = match i {
        0 => {
            json!({"broadcaster_user_id":"777","chatter_user_id":author,"chatter_user_name":"观众","message_id":id,
            "message":{"text":"试播杯是什么颜色？请用一句话回答。"}})
        }
        1 => json!({"broadcaster_user_id":"777","message_id":id,"target_user_id":author}),
        2 => json!({"broadcaster_user_id":"777","target_user_id":author}),
        _ => json!({"broadcaster_user_id":"777"}),
    };
    json!({"metadata":{"message_type":"notification","message_timestamp":chrono::Utc::now().to_rfc3339(),
        "subscription_type":kind,"subscription_version":"1","message_id":format!("event-{i}-{id}")},
        "payload":{"subscription":{"id":format!("sub-{i}"),"version":"1","type":kind,
            "condition":{"broadcaster_user_id":"777","user_id":"777"}},"event":body}})
}
type Peer = WebSocketStream<TcpStream>;
async fn send(peer: &mut Peer, v: Value) {
    peer.send(Message::Text(v.to_string().into()))
        .await
        .unwrap();
}
async fn welcome(listener: &TcpListener, id: &str) -> Peer {
    let (stream, addr) = listener.accept().await.unwrap();
    assert!(addr.ip().is_loopback());
    let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
    send(&mut ws,json!({"metadata":{"message_type":"session_welcome"},"payload":{"session":{"id":id,"status":"connected","keepalive_timeout_seconds":10}}})).await;
    ws
}
async fn wait_for(f: impl Fn() -> bool) {
    while !f() {
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}
async fn websocket(listener: TcpListener, gateway: String, s: Arc<Signals>) {
    let mut ws = welcome(&listener, "original").await;
    wait_for(|| s.subscriptions.load(SeqCst) >= 4).await;
    ws.send(Message::Ping(vec![1, 2, 3].into())).await.unwrap();
    assert_eq!(
        ws.next().await.unwrap().unwrap(),
        Message::Pong(vec![1, 2, 3].into())
    );
    let first = event(0, "private-source-id", "author-private");
    send(&mut ws, first.clone()).await;
    send(&mut ws, event(0, "moderated", "123")).await;
    send(&mut ws, event(2, "clear-user", "123")).await;
    send(
        &mut ws,
        json!({"metadata":{"message_type":"session_reconnect"},
        "payload":{"session":{"reconnect_url":format!("{gateway}?resume")}}}),
    )
    .await;
    let mut active = welcome(&listener, "migrated").await;
    assert!(matches!(ws.next().await, Some(Ok(Message::Close(_)))));
    s.resumed.store(true, SeqCst);
    send(&mut active, first).await;
    let mut shared = event(0, "other-channel", "567");
    shared["payload"]["event"]["source_broadcaster_user_id"] = json!("other");
    send(&mut active, shared).await;
    send(&mut active, event(0, "second", "579")).await;
    while !s.deleted.load(SeqCst) {
        send(
            &mut active,
            json!({"metadata":{"message_type":"session_keepalive"}}),
        )
        .await;
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    send(&mut active, event(1, "private-source-id", "author-private")).await;
    if s.restart {
        wait_for(|| s.validated.load(SeqCst) >= 2).await;
        send(&mut active, event(3, "all", "")).await;
        drop(active);
        active = welcome(&listener, "reopened").await;
        wait_for(|| s.subscriptions.load(SeqCst) >= 8).await;
    }
    while !s.revoked.load(SeqCst) {
        send(
            &mut active,
            json!({"metadata":{"message_type":"session_keepalive"}}),
        )
        .await;
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    send(
        &mut active,
        json!({"metadata":{"message_type":"revocation"}}),
    )
    .await;
}

pub(in crate::production::chat) struct Service {
    pub flags: Arc<Signals>,
    api: String,
    gateway: String,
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
    pub fn new(restart: bool) -> Self {
        let flags = Arc::new(Signals {
            restart,
            ..Default::default()
        });
        let s = flags.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let (stop, end) = tokio::sync::oneshot::channel();
        let thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let gateway = format!("ws://{}/ws", socket.local_addr().unwrap());
                tx.send((
                    format!("http://{}", listener.local_addr().unwrap()),
                    gateway.clone(),
                ))
                .unwrap();
                let router = Router::new()
                    .route("/device", post(device))
                    .route("/token", post(token))
                    .route("/validate", get(validate))
                    .route("/subscriptions", post(subscribe))
                    .route("/streams", get(streams))
                    .with_state(s.clone());
                tokio::select! {
                    _=end=>{},
                    _=async{axum::serve(listener,router).await.unwrap();}=>{},
                    _=websocket(socket,gateway,s)=>{}
                }
            });
        });
        let (api, gateway) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        Self {
            flags,
            api,
            gateway,
            stop: Some(stop),
            thread: Some(thread),
        }
    }

    fn client(&self) -> Client {
        Client {
            http: reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap(),
            app: "sampleapp".into(),
            login: "owner".into(),
            oauth: self.api.clone(),
            subscriptions: format!("{}/subscriptions", self.api),
            streams: format!("{}/streams", self.api),
            gateway: self.gateway.clone(),
        }
    }
    pub fn subscribe(&self) -> Feed {
        let client = self.client();
        spawn(Default::default(), move || Ok(client)).unwrap()
    }
}

#[test]
fn status_uses_rotated_token_and_only_queries_on_request() {
    let service = Service::new(true);
    let mut feed = service.subscribe();
    let until = Instant::now() + Duration::from_secs(15);
    // The second EventSub session cannot subscribe before the rotated
    // token has been accepted. Wait for this signal instead of sleeping.
    service.flags.deleted.store(true, SeqCst);
    while service.flags.subscriptions.load(SeqCst) < 8 {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(service.flags.lookups.load(SeqCst), 0);
    assert!(feed.check.ask(8));
    assert!(!feed.check.ask(8));
    loop {
        feed.check.tick(Some(8));
        if let Some(report) = feed.check.current() {
            assert_eq!(
                report,
                super::super::status::Report::Broadcast(orange_youtube::broadcast::State::Live)
            );
            break;
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(service.flags.refreshed_lookup.load(SeqCst));
    assert_eq!(service.flags.lookups.load(SeqCst), 1);
    service.flags.revoked.store(true, SeqCst);
    while !matches!(feed.try_recv(), Ok(Update::Stop(_))) {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn binds_owner_and_rejects_untrusted_reconnects() {
    assert!(valid("testapp", "owner_1"));
    assert!(!valid("testapp", "some channel"));
    let client = Client::new("testapp".into(), "owner".into()).unwrap();
    let valid = "wss://eventsub.wss.twitch.tv/ws?reconnect=opaque";
    assert_eq!(client.reconnect(valid).unwrap(), valid);
    for invalid in [
        "ws://eventsub.wss.twitch.tv/ws",
        "wss://eventsub.wss.twitch.tv.bad.example/ws",
        "wss://eventsub.wss.twitch.tv@bad.example/",
        "wss://eventsub.wss.twitch.tv:1234/ws",
        "wss://127.0.0.1/ws",
    ] {
        assert!(client.reconnect(invalid).is_err());
    }
}
#[tokio::test]
async fn foreign_channel_and_wrong_subscription_never_reach_inbox() {
    let (tx, mut rx) = mpsc::channel(4);
    let out = Output {
        tx,
        ctx: Default::default(),
    };
    let ids = std::array::from_fn(|i| format!("sub-{i}"));
    let mut msg = event(0, "one", "123");
    assert!(events::process(&msg, "other", &ids, &out).await.is_err());
    msg["payload"]["subscription"]["id"] = json!("unrelated");
    assert!(events::process(&msg, "777", &ids, &out).await.is_err());
    assert!(rx.try_recv().is_err());
}
#[test]
fn device_login_refresh_migration_moderation_restart_and_revocation() {
    let service = Service::new(true);
    let mut feed = service.subscribe();
    let start = Instant::now();
    let mut desk = Source::default();
    let mut selected = false;
    let mut cleared = false;
    let mut login = false;
    let mut removed = false;
    loop {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "Twitch contract timeout: {}",
            desk.status
        );
        let Ok(update) = feed.try_recv() else {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        };
        let done = matches!(update, Update::Stop(_));
        if matches!(update, Update::Twitch(Notice::Clear(_))) {
            cleared = true;
        }
        desk.apply(update);
        if let Some((code, _)) = &desk.code {
            assert_eq!(code, "ACTIVATE");
            login = true;
        }
        if desk.inbox.pending.len() == 2
            && desk.inbox.accepted == 3
            && service.flags.resumed.load(SeqCst)
            && !selected
        {
            assert_eq!(desk.inbox.accepted, 3);
            desk.inbox.choose(0, 1);
            service.flags.deleted.store(true, SeqCst);
            selected = true;
        }
        if desk.inbox.withdraw.is_some() && desk.inbox.pending.len() == 1 {
            removed = true;
        }
        if desk.inbox.gaps == 1 && desk.status == "正在读取" {
            assert!(desk.inbox.pending.is_empty());
            service.flags.revoked.store(true, SeqCst);
        }
        if done {
            break;
        }
    }
    assert!(login && selected && removed && cleared && desk.code.is_none());
    assert_eq!(desk.inbox.gaps, 1);
    assert_eq!(service.flags.subscriptions.load(SeqCst), 8);
    assert_eq!(service.flags.validated.load(SeqCst), 2);
    assert_eq!(service.flags.polls.load(SeqCst), 2);
    assert!(desk.status.contains("授权失效"));
}

#[test]
fn replayed_moderation_cannot_withdraw_a_newer_message() {
    let t = chrono::Utc::now();
    let mut desk = Source {
        start: t.timestamp() - 100,
        ..Default::default()
    };
    let question = |id: &str, at| {
        Update::Twitch(Notice::Event(Event::Text {
            id: id.to_owned(),
            author_id: "author".into(),
            author: "观众".into(),
            text: "问候".into(),
            at,
        }))
    };
    desk.apply(question("new", t));
    desk.inbox.choose(0, 1);
    desk.apply(question("pending", t));
    let old = t - chrono::Duration::seconds(5);
    desk.apply(Update::Twitch(Notice::Event(Event::Ban {
        author_id: "author".into(),
        at: old,
        seconds: Some(0),
    })));
    desk.apply(Update::Twitch(Notice::Clear(old.timestamp())));
    desk.apply(question("replayed", old));
    assert_eq!(desk.inbox.pending.len(), 1);
    assert!(desk.inbox.withdraw.is_none());
    desk.apply(Update::Twitch(Notice::Clear(t.timestamp())));
    assert!(desk.inbox.pending.is_empty() && desk.inbox.withdraw.is_some());
}

#[test]
fn wrong_channel_never_opens_eventsub() {
    let service = Service::new(false);
    let mut client = service.client();
    client.login = "different".into();
    let mut feed = spawn(Default::default(), move || Ok(client)).unwrap();
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < Duration::from_secs(12));
        match feed.try_recv() {
            Ok(Update::Stop(reason)) => {
                assert!(reason.contains("不匹配"));
                break;
            }
            Ok(Update::Twitch(Notice::Code(..))) => {}
            Err(mpsc::error::TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(20)),
            _ => panic!("unexpected authorization"),
        }
    }
    assert_eq!(service.flags.subscriptions.load(SeqCst), 0);
}

#[test]
fn disconnect_during_device_login_drops_polling() {
    let service = Service::new(false);
    let mut feed = service.subscribe();
    assert!(matches!(
        feed.blocking_recv(),
        Some(Update::Twitch(Notice::Code(..)))
    ));
    drop(feed);
    std::thread::sleep(Duration::from_millis(1250));
    assert_eq!(service.flags.polls.load(SeqCst), 0);
}

#[test]
fn authorization_code_only_paints_while_held_and_disconnect_clears_it() {
    use super::super::Platform;
    let ctx = egui::Context::default();

    let (tx, rx) = mpsc::channel(2);
    let mut desk = Source {
        target: 1,
        platform: Platform::Twitch,
        feed: Some(Feed::new(rx).0),
        login: "owner".into(),
        ..Default::default()
    };
    desk.apply(Update::Twitch(Notice::Code(
        "SAMPLECODE".to_owned(),
        Instant::now() + Duration::from_secs(90),
    )));
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 400.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| desk.source(ui, &Value::Null, &[]));
            },
        )
        .shapes
        .into_iter()
        .filter_map(|shape| match shape.shape {
            egui::Shape::Text(t) => {
                Some((t.galley.job.text.clone(), t.visual_bounding_rect().center()))
            }
            _ => None,
        })
        .collect::<HashMap<_, _>>()
    };
    draw(vec![]);
    let base = draw(vec![]);
    assert!(!base.contains_key("SAMPLECODE"));
    let reveal = base["按住查看授权码"];
    let button = |pos, pressed| {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    };
    assert!(draw(button(reveal, true)).contains_key("SAMPLECODE"));
    assert!(!draw(button(reveal, false)).contains_key("SAMPLECODE"));
    let disconnect = base["断开并清空评论"];
    draw(button(disconnect, true));
    draw(button(disconnect, false));
    assert!(desk.code.is_none() && tx.is_closed());
}

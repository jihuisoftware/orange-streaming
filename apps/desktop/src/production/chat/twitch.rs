//! One owner-authorized read-only EventSub session per active studio inbox.
//! Device codes, provider tokens and the subscription cursor live only here.
mod auth;
mod events;
#[cfg(test)]
pub(super) mod tests;

use super::collector::{Feed, Update};
use auth::{Client, Identity};
use eframe::egui;
use futures_util::{SinkExt, StreamExt};
use orange_youtube::Event;
use serde_json::Value;
use std::time::Duration;
use tokio::{
    net::TcpStream,
    sync::{mpsc, watch},
    time::{Instant, timeout, timeout_at},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
type Result<T> = std::result::Result<T, Failure>;
#[derive(Debug, PartialEq)]
enum Failure {
    Stop(&'static str),
    Lost,
}
use Failure::{Lost, Stop};
const INVALID: Failure = Stop("Twitch 返回异常，已停止读取");
const REVOKED: Failure = Stop("Twitch 授权失效，请重新连接");
const SCOPE: &str = "user:read:chat";
const KINDS: [&str; 4] = [
    "channel.chat.message",
    "channel.chat.message_delete",
    "channel.chat.clear_user_messages",
    "channel.chat.clear",
];
const GATEWAY: &str = "wss://eventsub.wss.twitch.tv/ws?keepalive_timeout_seconds=30";

pub(super) enum Notice {
    Code(String, Instant),
    Authorized,
    Ready,
    Event(Event),
    Clear(i64),
    Gap(u64),
}

pub(super) fn valid(client: &str, login: &str) -> bool {
    (1..=64).contains(&client.len())
        && client.bytes().all(|b| b.is_ascii_alphanumeric())
        && (1..=25).contains(&login.len())
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

struct Output {
    tx: mpsc::Sender<Update>,
    ctx: egui::Context,
}
impl Output {
    async fn send(&self, msg: Notice) -> Result<()> {
        // Preserve moderation events in order. An unresponsive UI closes
        // the feed instead of silently dropping a deletion.
        timeout(Duration::from_secs(3), self.tx.send(Update::Twitch(msg)))
            .await
            .map_err(|_| Stop("Twitch 评论积压，请重新连接"))?
            .map_err(|_| Lost)?;
        self.ctx.request_repaint();
        Ok(())
    }
}

pub(super) fn start(
    client: String,
    login: String,
    ctx: egui::Context,
) -> std::result::Result<Feed, &'static str> {
    if !valid(&client, &login) {
        return Err("请核对 Twitch 应用 Client ID 和频道登录名");
    }
    spawn(ctx, move || Client::new(client, login))
}

fn spawn(
    ctx: egui::Context,
    make: impl FnOnce() -> Result<Client> + Send + 'static,
) -> std::result::Result<Feed, &'static str> {
    let (tx, rx) = mpsc::channel(64);
    let (feed, queries) = Feed::new(rx);
    std::thread::Builder::new()
        .name("studio-eventsub".into())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async {
                let out = Output { tx, ctx };
                tokio::select! {
                    biased;
                    _=out.tx.closed()=>{},
                    result=async{run(make()?,&out,queries).await}=>{
                        let reason=match result{
                            Err(Stop(message))=>message,
                            _=>"Twitch 连接中断，请重新连接",
                        };
                        let _=out.tx.send(Update::Stop(reason)).await;
                        out.ctx.request_repaint();
                    }
                }
            })
        })
        .map_err(|_| "无法启动 Twitch 采集线程")?;
    Ok(feed)
}

async fn run(client: Client, out: &Output, queries: super::status::Queries) -> Result<()> {
    let token = client.authorize(out).await?;
    let identity = client.validate(&token.access).await?;
    out.send(Notice::Authorized).await?;
    let (tx, rx) = watch::channel(token.access.clone());
    tokio::select! {
        biased;
        result=client.maintain(token,&identity,tx)=>result,
        result=sessions(&client,&identity,out,rx.clone())=>result,
        _=queries.serve(&out.ctx,||client.broadcast(&identity,rx.borrow().clone()))=>Err(Lost)
    }
}

async fn sessions(
    client: &Client,
    identity: &Identity,
    out: &Output,
    access: watch::Receiver<String>,
) -> Result<()> {
    let mut delay = 1;
    loop {
        let start = Instant::now();
        let key = access.borrow().clone();
        match session(client, identity, &key, out).await {
            Err(Lost) => {}
            other => return other,
        }
        if start.elapsed() >= Duration::from_secs(60) {
            delay = 1;
        }
        out.send(Notice::Gap(delay)).await?;
        tokio::time::sleep(Duration::from_secs(delay)).await;
        delay = (delay * 2).min(60);
    }
}

struct Connection {
    ws: Socket,
    id: String,
    idle: Duration,
}

async fn read(ws: &mut Socket) -> Result<Value> {
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(t))) => return serde_json::from_str(&t).map_err(|_| INVALID),
            Some(Ok(Message::Ping(_))) => ws.flush().await.map_err(|_| Lost)?,
            Some(Ok(Message::Pong(_))) => {}
            Some(Ok(Message::Close(Some(frame)))) if u16::from(frame.code) == 4001 => {
                return Err(INVALID);
            }
            _ => return Err(Lost),
        }
    }
}

async fn open(url: &str) -> Result<Connection> {
    let config = WebSocketConfig::default()
        .max_message_size(Some(128 * 1024))
        .max_frame_size(Some(128 * 1024));
    let (mut ws, _) = connect_async_with_config(url, Some(config), true)
        .await
        .map_err(|_| Lost)?;
    let msg = read(&mut ws).await?;
    let welcome = &msg["payload"]["session"];
    if msg["metadata"]["message_type"] != "session_welcome" || welcome["status"] != "connected" {
        return Err(INVALID);
    }
    let id = events::field(&welcome["id"])?.to_owned();
    let seconds = welcome["keepalive_timeout_seconds"]
        .as_u64()
        .filter(|v| (10..=600).contains(v))
        .ok_or(INVALID)?;
    Ok(Connection {
        ws,
        id,
        idle: Duration::from_secs(seconds + 2),
    })
}

async fn session(client: &Client, identity: &Identity, access: &str, out: &Output) -> Result<()> {
    let mut socket = timeout(Duration::from_secs(12), open(&client.gateway))
        .await
        .map_err(|_| Lost)??;
    let subs = client.subscribe(access, &identity.user, &socket.id).await?;
    out.send(Notice::Ready).await?;
    loop {
        let message = timeout(socket.idle, read(&mut socket.ws))
            .await
            .map_err(|_| Lost)??;
        if let Some(url) = events::process(&message, &identity.user, &subs, out).await? {
            // The new session inherits the subscriptions. Keep receiving
            // events on the original socket until the replacement welcomes us.
            let next = client.reconnect(url)?;
            let pending = timeout_at(Instant::now() + Duration::from_secs(25), open(next));
            tokio::pin!(pending);
            loop {
                tokio::select! {
                    biased;
                    result=&mut pending=>{
                        let replacement=result.map_err(|_|Lost)??;
                        let _=timeout(Duration::from_secs(1),socket.ws.close(None)).await;
                        socket=replacement;
                        break;
                    },
                    old=read(&mut socket.ws)=>{
                        if events::process(&old?,&identity.user,&subs,out).await?.is_some(){return Err(Lost);}
                    }
                }
            }
        }
    }
}

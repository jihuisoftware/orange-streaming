use crate::config::Destination;
use crate::rtmp::{Feed, Headers, Message, Result, Socket, handshake};
use bytes::Bytes;
use rml_rtmp::handshake::PeerType;
use rml_rtmp::sessions::{
    ClientSession, ClientSessionConfig, ClientSessionEvent as Event, ClientSessionResult as Item,
    PublishRequestType,
};
use rml_rtmp::time::RtmpTimestamp;
use std::io;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

fn status(id: &str, state: &str, bytes: u64) {
    crate::monitor::report(serde_json::json!({"destination":id,"state":state,"media_bytes":bytes}));
}
#[derive(Debug)]
struct TlsHandshake;
impl std::fmt::Display for TlsHandshake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RTMPS TLS handshake failed")
    }
}
impl std::error::Error for TlsHandshake {}

pub async fn run(dest: Destination, feed: Feed, mut enabled: tokio::sync::watch::Receiver<bool>) {
    let secure = dest.url().is_ok_and(|url| url.scheme() == "rtmps");
    crate::monitor::report(
        serde_json::json!({"destination":dest.id,"platform":dest.platform,"transport":if secure{"rtmps"}else{"rtmp"},
            "ca_sha256":dest.trust_anchor.as_ref().and_then(|a|a.fingerprint().ok())}),
    );
    loop {
        if !*enabled.borrow_and_update() {
            status(&dest.id, "stopped", 0);
            if enabled.changed().await.is_err() {
                return;
            }
            continue;
        }
        status(&dest.id, "connecting", 0);
        tokio::select! {
            changed = enabled.changed() => if changed.is_err() {return;},
            result = forward(&dest, &feed) => {
                // Peer errors can contain credentials. Expose only the error category.
                let kind = result.err().map(|e|if e.get_ref().is_some_and(|inner|inner.is::<TlsHandshake>()){
                    "tls_handshake".into()
                }else{format!("{:?}",e.kind())});
                crate::meter::retry(&dest.id);
                crate::monitor::report(serde_json::json!({"destination":dest.id,"state":"retrying","error_kind":kind}));
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(1)) => (),
                    changed = enabled.changed() => if changed.is_err() {return;},
                }
            }
        }
    }
}

struct Publisher {
    socket: Box<dyn Socket>,
    session: ClientSession,
    published: bool,
}

impl Publisher {
    async fn connect(dest: &Destination) -> Result<Self> {
        let url = dest.url().map_err(io::Error::other)?;
        let host = url.host_str().unwrap().trim_matches(['[', ']']);
        let tls = url.scheme() == "rtmps";
        let tcp =
            TcpStream::connect((host, url.port().unwrap_or(if tls { 443 } else { 1935 }))).await?;
        tcp.set_nodelay(true)?;
        let mut socket: Box<dyn Socket> = if tls {
            let connector = orange_credentials::rtmps::connector(&url, dest.trust_anchor.as_ref())
                .map_err(io::Error::other)?;
            Box::new(
                tokio_native_tls::TlsConnector::from(connector)
                    .connect(host, tcp)
                    .await
                    .map_err(|_| io::Error::other(TlsHandshake))?,
            )
        } else {
            Box::new(tcp)
        };
        let leftover = handshake(socket.as_mut(), PeerType::Client).await?;
        let mut config = ClientSessionConfig::new();
        config.tc_url = Some(url.as_str().to_owned());
        let (session, initial) = ClientSession::new(config).map_err(io::Error::other)?;
        let mut publisher = Self {
            socket,
            session,
            published: false,
        };
        for item in initial {
            publisher.write(item).await?;
        }
        let connect = publisher
            .session
            .request_connection(url.path().trim_start_matches('/').to_owned())
            .map_err(io::Error::other)?;
        publisher.write(connect).await?;
        publisher.handle(&leftover, dest).await?;
        let mut buf = [0; 8192];
        while !publisher.published {
            let count = publisher.socket.read(&mut buf).await?;
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            publisher.handle(&buf[..count], dest).await?;
        }
        Ok(publisher)
    }

    async fn write(&mut self, item: Item) -> Result<()> {
        if let Item::OutboundResponse(packet) = item {
            timeout(Duration::from_secs(4), self.socket.write_all(&packet.bytes)).await??;
        }
        Ok(())
    }

    async fn handle(&mut self, buf: &[u8], dest: &Destination) -> Result<()> {
        for item in self.session.handle_input(buf).map_err(io::Error::other)? {
            match item {
                Item::RaisedEvent(Event::ConnectionRequestAccepted) => {
                    let request = self
                        .session
                        .request_publishing(dest.stream_key.clone(), PublishRequestType::Live)
                        .map_err(io::Error::other)?;
                    self.write(request).await?;
                }
                Item::RaisedEvent(Event::PublishRequestAccepted) => self.published = true,
                Item::RaisedEvent(Event::ConnectionRequestRejected { .. }) => {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                Item::RaisedEvent(Event::UnhandleableOnStatusCode { code })
                    if code.contains("Failed")
                        || code.contains("BadName")
                        || code.contains("Denied")
                        || code.ends_with("Stop") =>
                {
                    return Err(io::Error::other("publish ended"));
                }
                other => self.write(other).await?,
            }
        }
        Ok(())
    }

    async fn media(&mut self, video: bool, time: u32, data: Bytes) -> Result<()> {
        let time = RtmpTimestamp::new(time);
        let item = if video {
            self.session.publish_video_data(data, time, false)
        } else {
            self.session.publish_audio_data(data, time, false)
        }
        .map_err(io::Error::other)?;
        self.write(item).await
    }

    async fn headers(&mut self, headers: &Headers) -> Result<()> {
        if let Some(meta) = &headers.metadata {
            let item = self
                .session
                .publish_metadata(meta)
                .map_err(io::Error::other)?;
            self.write(item).await?;
        }
        if let Some(data) = &headers.video {
            self.media(true, 0, data.clone()).await?;
        }
        if let Some(data) = &headers.audio {
            self.media(false, 0, data.clone()).await?;
        }
        Ok(())
    }
}

struct Attempt<'a> {
    id: &'a str,
    bytes: u64,
}
impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        crate::monitor::report(
            serde_json::json!({"destination":self.id,"completed_bytes":self.bytes}),
        );
    }
}
async fn forward(dest: &Destination, feed: &Feed) -> Result<()> {
    static CONNECTION: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);
    let mut publisher = timeout(Duration::from_secs(12), Publisher::connect(dest)).await??;
    let connection = CONNECTION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (mut headers, mut rx) = feed.subscribe();
    let mut base = None;
    let mut attempt = Attempt {
        id: &dest.id,
        bytes: 0,
    };
    let mut last_report = Instant::now();
    let mut startup = true;
    let mut buf = [0; 8192];
    status(&dest.id, "waiting_keyframe", 0);
    loop {
        tokio::select! {
            read = publisher.socket.read(&mut buf) => {
                let n = read?;
                if n == 0 {return Err(io::ErrorKind::UnexpectedEof.into());}
                publisher.handle(&buf[..n], dest).await?;
            }
            message = rx.recv() => {
                let msg = message.map_err(io::Error::other)?;
                if base.is_none() {
                    headers.update(&msg);
                    if let Message::Video(ts,data) = &msg
                        && data.starts_with(&[0x17,1]) && headers.video.is_some() {
                            publisher.headers(&headers).await?;
                            base = Some(*ts);
                            crate::monitor::report(serde_json::json!({"destination":dest.id,"source_origin_ms":ts}));
                    }
                }
                let Some(origin) = base else {continue};
                let (video, ts, data) = match msg {
                    Message::Video(t,d) => (true,t,d),
                    Message::Audio(t,d) => (false,t,d),
                    Message::Metadata(m) => {
                        let item = publisher.session.publish_metadata(&m).map_err(io::Error::other)?;
                        publisher.write(item).await?;
                        continue;
                    }
                };
                // Ignore a trailing audio packet from immediately before the origin.
                let elapsed = ts.wrapping_sub(origin);
                if !startup || elapsed as i32 >= 0 {
                    if elapsed >= 1000 {startup=false;}
                    let first = attempt.bytes == 0;
                    let len = data.len();
                    let frame=(video && data.get(1)==Some(&1)).then_some(ts);
                    publisher.media(video,elapsed,data).await?;
                    crate::meter::packet(&dest.id,len,frame);
                    attempt.bytes += len as u64;
                    if first || last_report.elapsed() >= Duration::from_secs(1) {
                        crate::monitor::report(serde_json::json!({"destination":dest.id,"state":"sending","connection":connection,"media_bytes":attempt.bytes}));
                        last_report = Instant::now();
                    }
                }
            }
        }
    }
}

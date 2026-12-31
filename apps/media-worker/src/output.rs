mod feedback;
mod opening;
mod reconnect;
mod retry;
use crate::config::Destination;
use crate::rtmp::{Feed, Headers, Message, Result, Socket, handshake};
use bytes::Bytes;
use feedback::{Feedback, LinkError};
use orange_program::viewing::NetworkPath;
pub use retry::Switch;
use rml_rtmp::handshake::PeerType;
use rml_rtmp::sessions::{
    ClientSession, ClientSessionConfig, ClientSessionEvent as Event, ClientSessionResult as Item,
    PublishRequestType,
};
use rml_rtmp::time::RtmpTimestamp;
use std::io;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::watch;
use tokio::task::JoinSet;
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

#[derive(Default)]
struct Quality {
    backoff: retry::Backoff,
    retries: u64,
    skipped_frames: u64,
    previous_video: Option<u64>,
    peak_queue: usize,
    interval_peak: usize,
    lagged_packets: u64,
}
impl Quality {
    fn sent(&mut self, number: u64) {
        if let Some(last) = self.previous_video.replace(number) {
            self.skipped_frames += number.saturating_sub(last).saturating_sub(1);
        }
    }
    fn counters(&mut self) -> serde_json::Value {
        let interval_peak = std::mem::take(&mut self.interval_peak);
        serde_json::json!({"retries":self.retries,"skipped_frames":self.skipped_frames,
            "queue_peak":self.peak_queue,"interval_peak":interval_peak,"lagged_packets":self.lagged_packets})
    }
}

/// A producer owns its senders. Stop all of them concurrently, with one
/// deadline for the whole set, even if one peer stops reading.
pub struct Group {
    finish: watch::Sender<bool>,
    tasks: JoinSet<()>,
}

impl Group {
    pub fn new() -> Self {
        Self {
            finish: watch::channel(false).0,
            tasks: JoinSet::new(),
        }
    }

    pub fn publish(&mut self, dest: Destination, feed: Feed, control: retry::Control) {
        // Subscribe before acknowledging a new upstream. Its first IDR
        // can arrive before the sender task is polled for the first time.
        let initial = if *control.enabled.borrow() {
            opening::Input::prepare(&feed)
        } else {
            None
        };
        self.tasks
            .spawn(run(dest, feed, control, self.finish.subscribe(), initial));
    }

    // On failure, cancel immediately. Wait for every socket to be dropped
    // before the next upstream can acquire this room's publishing permit.
    pub async fn finish(mut self, clean: bool) {
        if !clean {
            self.tasks.shutdown().await;
            return;
        }
        self.finish.send_replace(true);
        if timeout(Duration::from_millis(1000), async {
            while self.tasks.join_next().await.is_some() {}
        })
        .await
        .is_err()
        {
            crate::monitor::report(serde_json::json!({"publish_cutoff":true}));
            self.tasks.shutdown().await;
        }
    }
}

async fn run(
    dest: Destination,
    feed: Feed,
    control: retry::Control,
    mut finish: watch::Receiver<bool>,
    mut initial: Option<opening::Input>,
) {
    let retry::Control {
        mut enabled,
        delay,
        reconnect,
    } = control;
    let mut quality = Quality::default();
    let secure = dest.url().is_ok_and(|url| url.scheme() == "rtmps");
    crate::monitor::report(
        serde_json::json!({"destination":dest.id,"platform":dest.platform,"loopback":dest.loopback(),"transport":if secure{"rtmps"}else{"rtmp"},
            "ca_sha256":dest.trust_anchor.as_ref().and_then(|a|a.fingerprint().ok())}),
    );
    while !*finish.borrow() && enabled.has_changed().is_ok() {
        // Leave an early subscription's watch version untouched. A
        // disable/enable pair must cancel even before the first poll.
        let early = initial.take();
        if early.is_none() && !*enabled.borrow_and_update() {
            quality.previous_video = None;
            quality.backoff.reset();
            status(&dest.id, "stopped", 0);
            tokio::select! {
                _=finish.changed()=>return,
                changed=enabled.changed()=>if changed.is_err(){return;},
            }
            continue;
        }
        status(&dest.id, "connecting", 0);
        let result = attempt(
            &dest,
            &feed,
            &mut quality,
            &mut enabled,
            &mut finish,
            &reconnect,
            early.or_else(|| opening::Input::prepare(&feed)),
        )
        .await;
        if let Err(error) = result
            && !*finish.borrow()
            && *enabled.borrow()
        {
            // Peer errors can contain credentials. Expose only the error category.
            let kind: String = {
                if let Some(reason) = error.get_ref().and_then(|v| v.downcast_ref::<LinkError>()) {
                    reason.code().into()
                } else if error
                    .get_ref()
                    .is_some_and(|inner| inner.is::<TlsHandshake>())
                {
                    "tls_handshake".into()
                } else {
                    format!("{:?}", error.kind())
                }
            };
            crate::meter::retry(&dest.id);
            quality.retries += 1;
            crate::monitor::report(
                serde_json::json!({"destination":dest.id,"state":"retrying","error_kind":kind,"quality":quality.counters()}),
            );
            tokio::select! {
                _ = finish.changed() => return,
                _ = delay.wait(quality.backoff.next()) => (),
                changed = enabled.changed() => if changed.is_err() {return;},
            }
        }
    }
}

struct Publisher {
    socket: Box<dyn Socket>,
    session: ClientSession,
    published: bool,
    writing: bool,
    feedback: Feedback,
    network: NetworkPath,
}

impl Publisher {
    async fn connect(dest: &Destination) -> Result<Self> {
        let url = dest.url().map_err(io::Error::other)?;
        let host = url.host_str().unwrap().trim_matches(['[', ']']);
        let tls = url.scheme() == "rtmps";
        let (tcp, network) =
            orange_rtmp::dial::connect(host, url.port().unwrap_or(if tls { 443 } else { 1935 }))
                .await?;
        let tcp = crate::supervisor::Guarded::wrap(tcp);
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
            writing: false,
            network,
            feedback: Default::default(),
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
            self.writing = true;
            timeout(Duration::from_secs(4), self.socket.write_all(&packet.bytes)).await??;
            self.writing = false;
        }
        Ok(())
    }

    async fn close(&mut self) -> Result<()> {
        // A toggle can cancel write_all halfway through an RTMP chunk.
        // Never append a control command to an incomplete chunk.
        if self.writing {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let packets = self.session.stop_publishing().map_err(io::Error::other)?;
        if packets.is_empty() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        for packet in packets {
            self.write(packet).await?;
        }
        self.socket.flush().await?;
        self.socket.shutdown().await?;
        Ok(())
    }

    async fn probe(&mut self) -> Result<()> {
        if self.feedback.next_probe(Instant::now())? {
            let (packet, stamp) = self.session.send_ping_request().map_err(io::Error::other)?;
            let at = Instant::now();
            self.write(Item::OutboundResponse(packet)).await?;
            self.feedback.sent(stamp.value, at);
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
                Item::RaisedEvent(Event::PingResponseReceived { timestamp }) => {
                    self.feedback.pong(timestamp.value, Instant::now())
                }
                Item::RaisedEvent(Event::AcknowledgementReceived { bytes_received }) => {
                    self.feedback.ack(bytes_received, Instant::now())
                }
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
    connection: i64,
    bytes: u64,
    runs: orange_program::viewing::MediaRuns,
    network: NetworkPath,
}
impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        crate::monitor::report(
            serde_json::json!({"destination":self.id,"completed_connection":self.connection,"completed_bytes":self.bytes,"final_runs":self.runs,"completed_network":self.network}),
        );
    }
}
async fn attempt(
    dest: &Destination,
    feed: &Feed,
    quality: &mut Quality,
    enabled: &mut watch::Receiver<bool>,
    finish: &mut watch::Receiver<bool>,
    reconnect: &reconnect::Slot,
    mut early: Option<opening::Input>,
) -> Result<()> {
    let started = Instant::now();
    let mut publisher = tokio::select! {
        biased;
        _=finish.changed()=>return Ok(()),
        _=enabled.changed()=>return Ok(()),
        result=timeout(Duration::from_secs(12),Publisher::connect(dest))=>result??,
        _=opening::Input::collect(&mut early,feed)=>unreachable!(),
    };
    let input = opening::Input::connected(feed, early);
    let (mut link, interrupt) = reconnect.begin();
    let restart = tokio::select! {
        biased;
        _=enabled.changed()=>false,
        Ok(())=interrupt=>true,
        result=forward(dest,input,quality,&mut publisher,started,finish,&mut link)=>{result?;false},
    };
    let number = link.id;
    drop(link);
    if restart {
        // End this transport before the same sender loop opens the next
        // one. Do not append an unpublish command to a possible partial write.
        drop(publisher);
        crate::monitor::report(
            serde_json::json!({"destination":dest.id,"state":"connecting",
            "manual_reconnect":number,"media_bytes":0}),
        );
        return Ok(());
    }
    // Either the producer completed or this route was stopped. A peer may
    // have disconnected already. Do not turn a failed close into a retry.
    let end = match timeout(Duration::from_millis(300), publisher.close()).await {
        Ok(Ok(())) => "sent",
        Ok(Err(_)) => "unconfirmed",
        Err(_) => "timeout",
    };
    crate::monitor::report(serde_json::json!({"destination":dest.id,"publish_end":end}));
    Ok(())
}

async fn forward(
    dest: &Destination,
    input: opening::Input,
    quality: &mut Quality,
    publisher: &mut Publisher,
    started: Instant,
    finish: &mut watch::Receiver<bool>,
    link: &mut reconnect::Attempt,
) -> Result<()> {
    let connected = Instant::now();
    let mut probes = tokio::time::interval_at(
        tokio::time::Instant::now() + Duration::from_secs(1),
        Duration::from_secs(2),
    );
    probes.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut key_wait_ms = 0;
    let connection = link.id;
    let opening::Input {
        mut headers,
        packets: mut rx,
    } = input;
    let opening = rx.metrics();
    let mut base = None;
    let origin_clock = crate::monitor::origin();
    let mut attempt = Attempt {
        id: &dest.id,
        connection,
        bytes: 0,
        runs: Default::default(),
        network: publisher.network,
    };
    let mut last_report = Instant::now();
    let mut last_bytes = 0;
    let mut frames = 0u64;
    let mut startup = true;
    let mut delivery = None;
    let mut gap = None;
    let mut buf = [0; 8192];
    status(&dest.id, "waiting_keyframe", 0);
    let mut draining = false;
    loop {
        if draining && rx.is_empty() {
            return Ok(());
        }
        tokio::select! {
            _=finish.changed(), if !draining => {draining=true;}
            _=probes.tick()=>publisher.probe().await?,
            read = publisher.socket.read(&mut buf) => {
                let n = read?;
                if n == 0 {return Err(io::ErrorKind::UnexpectedEof.into());}
                publisher.handle(&buf[..n], dest).await?;
            }
            message = rx.recv() => {
                let packet=message.map_err(|error|{
                    if let tokio::sync::broadcast::error::RecvError::Lagged(n)=error {
                        quality.lagged_packets+=n;
                        crate::meter::lagged(&dest.id,n);
                        return LinkError::Overrun.error();
                    }
                    io::Error::other(error)
                })?;
                // Do not race through a stale burst after the transport
                // unblocks. Drop this one socket, then rejoin on a fresh IDR.
                let queued=rx.len();
                let age=packet.enqueued.elapsed();
                crate::meter::dequeue(&dest.id,queued,age);
                if age>Duration::from_millis(1500){
                    return Err(LinkError::Backlog.error());
                }
                let msg=packet.message;
                quality.peak_queue=quality.peak_queue.max(queued);
                quality.interval_peak=quality.interval_peak.max(queued);
                if base.is_none() {
                    headers.update(&msg);
                    if let Message::Video(ts,data) = &msg
                        && data.starts_with(&[0x17,1]) && headers.video.is_some() {
                            key_wait_ms=connected.elapsed().as_millis();
                            publisher.headers(&headers).await?;
                            if packet.enqueued.elapsed()>Duration::from_millis(1500){return Err(LinkError::Backlog.error());}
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
                    let frame=packet.video_number.map(|_|ts);
                    let media=frame.is_some() || !video && data.get(1)==Some(&1);
                    publisher.media(video,elapsed,data).await?;
                    if !media {continue;}
                    let now=Instant::now();
                    let sent=delivery.get_or_insert_with(||std::sync::Arc::new(crate::monitor::Delivery::new(connection,now)));
                    sent.sent(video,now);
                    let retired=attempt.runs.sent(video,now.duration_since(origin_clock).as_millis() as u64);
                    let issue=sent.tracks(now).gap();
                    if gap!=issue{
                        use orange_program::viewing::Gap;
                        let state=match issue {
                            Some(Gap::Video)=>"video",
                            Some(Gap::Audio)=>"audio",
                            Some(Gap::Both)=>"both",
                            None=>"resumed",
                        };
                        crate::monitor::track_event(&dest.id,connection,state);
                        gap=issue;
                    }
                    if first {
                        link.published();
                        quality.backoff.reset();
                    }
                    let skipped_before=quality.skipped_frames;
                    attempt.bytes += len as u64;
                    if let Some(number)=packet.video_number {
                        frames+=1;
                        quality.sent(number);
                    }
                    crate::meter::packet(&dest.id,len,frame,quality.skipped_frames-skipped_before);
                    let regular = first || last_report.elapsed() >= Duration::from_secs(1);
                    if regular || retired.is_some() {
                        let mut report=serde_json::json!({"destination":dest.id,"state":"sending","connection":connection,"media_bytes":attempt.bytes,"media_runs":attempt.runs});
                        if let Some(retired)=retired {
                            report["retired_runs"]=serde_json::json!(retired);
                        }
                        // Report a split immediately without shortening the rate sample.
                        if !regular {
                            crate::monitor::sending(report,sent);
                            continue;
                        }
                        let mut stats=quality.counters();
                        stats["network"]=serde_json::json!(publisher.network);
                        stats["connect_ms"]=serde_json::json!(connected.duration_since(started).as_millis());
                        stats["keyframe_wait_ms"]=serde_json::json!(key_wait_ms);
                        if let Some(prefix)=&opening {stats["relay_opening"]=serde_json::json!(prefix);}
                        publisher.feedback.report(&mut stats,Instant::now());
                        if !first {
                            let seconds=last_report.elapsed().as_secs_f64();
                            stats["media_kbps"]=serde_json::json!(((attempt.bytes-last_bytes) as f64*0.008/seconds).round() as u64);
                            stats["video_fps"]=serde_json::json!(frames as f64/seconds);
                        }
                        report["quality"]=stats;
                        crate::monitor::sending(report,sent);
                        last_bytes=attempt.bytes;
                        frames=0;
                        last_report = Instant::now();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn an_interrupted_chunk_is_never_followed_by_a_shutdown_command() {
        let (socket, mut reader) = tokio::io::duplex(1);
        let (session, _) = ClientSession::new(ClientSessionConfig::new()).unwrap();
        let mut sender = Publisher {
            socket: Box::new(socket),
            session,
            published: true,
            network: NetworkPath {
                ipv6: false,
                attempts: 1,
                selected: 1,
                lookup_ms: 0,
                tcp_ms: 0,
            },
            writing: false,
            feedback: Default::default(),
        };
        let chunk = Item::OutboundResponse(rml_rtmp::chunk_io::Packet {
            bytes: vec![0x31, 0x32],
            can_be_dropped: false,
        });
        tokio::select! {
            biased;
            _=sender.write(chunk)=>panic!("second byte must be blocked"),
            _=tokio::task::yield_now()=>{}
        }
        assert_eq!(reader.read_u8().await.unwrap(), 0x31);
        assert_eq!(
            sender.close().await.unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        drop(sender);
        let mut suffix = vec![];
        reader.read_to_end(&mut suffix).await.unwrap();
        assert!(suffix.is_empty());
    }

    #[test]
    fn only_actual_video_gaps_after_the_first_success_count() {
        let mut q = Quality::default();
        q.sent(150);
        q.sent(151);
        q.sent(176);
        assert_eq!(q.skipped_frames, 24);
        q.previous_video = None;
        q.sent(220);
        assert_eq!(q.skipped_frames, 24);
    }
}

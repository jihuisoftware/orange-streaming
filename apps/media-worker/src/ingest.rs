use crate::config::Config;
use crate::output;
use crate::rtmp::{Feed, Message, Result, handshake};
use rml_rtmp::handshake::PeerType;
use rml_rtmp::sessions::{
    ServerSession, ServerSessionConfig, ServerSessionEvent as Event, ServerSessionResult as Item,
};
use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;
use tokio::time::timeout;

pub struct Room {
    pub local_handoff: bool,
    pub local_standby: bool,
    pub standby: crate::standby::Standby,
    pub handoff: crate::handoff::Handoff,
    pub mixer: crate::mixer::Mixer,
    pub recorder: Arc<crate::recording::Recorder>,
    pub scenes: Option<crate::scenes::Switcher>,
    pub listen: crate::listen::Hub,
    pub script: Option<crate::playout::Player>,
    pub voice: Option<crate::live_voice::Voice>,
    pub config: Config,
    pub switches: Vec<watch::Sender<bool>>,
    pub publisher: Semaphore,
}

impl Room {
    pub fn suspend_host(&self) {
        self.handoff.invalidate();
        if let Some(voice) = &self.voice {
            voice.cancel();
        }
    }
}

pub async fn receive(mut tcp: TcpStream, room: Arc<Room>) -> Result<()> {
    tcp.set_nodelay(true)?;
    let remaining = handshake(&mut tcp, PeerType::Server).await?;
    let (mut session, initial) =
        ServerSession::new(ServerSessionConfig::new()).map_err(io::Error::other)?;
    let mut events = VecDeque::from(initial);
    let mut permit = None;
    let feed = Feed::new(room.recorder.clone(), None);
    let mut outputs = JoinSet::new();
    events.extend(session.handle_input(&remaining).map_err(io::Error::other)?);
    let mut buf = [0; 16384];
    let admission = Instant::now();
    let result = async {
        loop {
            while let Some(item) = events.pop_front() {
                let mut accept = None;
                match item {
                    Item::OutboundResponse(packet) => {
                        timeout(Duration::from_secs(4), tcp.write_all(&packet.bytes)).await??;
                    }
                    Item::RaisedEvent(event) => match event {
                        Event::ConnectionRequested {
                            app_name,
                            request_id,
                        } if app_name == room.config.app => accept = Some(request_id),
                        Event::ReleaseStreamRequested {
                            stream_key,
                            request_id,
                            ..
                        } if stream_key == room.config.stream_key => accept = Some(request_id),
                        Event::PublishStreamRequested {
                            app_name,
                            stream_key,
                            request_id,
                            ..
                        } if permit.is_none()
                            && app_name == room.config.app
                            && stream_key == room.config.stream_key =>
                        {
                            permit = Some(
                                room.publisher
                                    .try_acquire()
                                    .map_err(|_| io::Error::other("source already active"))?,
                            );
                            accept = Some(request_id);
                            for (dest, switch) in
                                room.config.destinations.iter().zip(&room.switches)
                            {
                                outputs.spawn(output::run(
                                    dest.clone(),
                                    feed.clone(),
                                    switch.subscribe(),
                                ));
                            }
                            crate::monitor::report(serde_json::json!({"source":"publishing"}));
                        }
                        Event::PublishStreamRequested { .. }
                        | Event::ConnectionRequested { .. }
                        | Event::ReleaseStreamRequested { .. }
                        | Event::PlayStreamRequested { .. } => {
                            return Err(io::ErrorKind::PermissionDenied.into());
                        }
                        Event::PublishStreamFinished { .. } => return Ok(()),
                        Event::StreamMetadataChanged { metadata, .. } if permit.is_some() => {
                            feed.send(Message::Metadata(metadata))?
                        }
                        Event::VideoDataReceived {
                            timestamp, data, ..
                        } if permit.is_some() => {
                            feed.send(Message::Video(timestamp.value, data.clone()))?;
                            crate::monitor::input_media(true, &data);
                        }
                        Event::AudioDataReceived {
                            timestamp, data, ..
                        } if permit.is_some() => {
                            feed.send(Message::Audio(timestamp.value, data.clone()))?;
                            crate::monitor::input_media(false, &data);
                        }
                        _ => (),
                    },
                    _ => (),
                }
                if let Some(id) = accept {
                    events.extend(session.accept_request(id).map_err(io::Error::other)?);
                }
            }
            if permit.is_none() && admission.elapsed() > Duration::from_secs(10) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let n = timeout(Duration::from_secs(15), tcp.read(&mut buf)).await??;
            if n == 0 {
                return Ok(());
            }
            events.extend(session.handle_input(&buf[..n]).map_err(io::Error::other)?);
        }
    }
    .await;
    outputs.shutdown().await;
    if permit.is_some() {
        room.recorder.disconnected();
        crate::monitor::report(serde_json::json!({"source":"idle"}));
    }
    result
}

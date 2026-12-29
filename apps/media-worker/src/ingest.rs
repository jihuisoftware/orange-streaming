pub(crate) mod video;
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
use tokio::time::timeout;

pub struct Room {
    pub live_captions: Option<crate::caption_control::Controller>,
    pub gestures: crate::gestures::Controller,
    pub cards: Option<crate::cards::Controller>,
    pub end_timer: Option<crate::end_timer::Timer>,
    pub local_handoff: bool,
    pub local_reconnect: bool,
    pub local_standby: bool,
    pub standby: crate::standby::Standby,
    pub handoff: crate::handoff::Handoff,
    pub picture_watch: crate::native::picture::Watch,
    pub mixer: crate::mixer::Mixer,
    pub recorder: Arc<crate::recording::Recorder>,
    pub scenes: Option<crate::scenes::Switcher>,
    pub listen: crate::listen::Hub,
    pub script: Option<crate::playout::Player>,
    pub voice: Option<crate::live_voice::Voice>,
    pub config: Config,
    pub switches: Vec<output::Switch>,
    pub publication: Option<crate::publication::Controller>,
    pub publisher: Semaphore,
}

impl Room {
    // The card controller is created only for local, authenticated scene
    // sessions. Previews, external sources and supervised nodes never get it.
    pub(crate) fn supports_scene_controls(&self) -> bool {
        self.local_standby && self.scenes.is_some() && self.cards.is_some()
    }
    pub fn suspend_host(&self) {
        // Only local speaking hosts expose a handoff revision. Visual-only
        // and supervised presenters fence changes with the standby gate.
        if self.local_handoff {
            self.handoff.invalidate();
        }
        if let Some(voice) = &self.voice {
            voice.cancel();
        }
    }
}

// A paused publisher can release seconds of valid audio/video in a single
// socket read burst. Give the independent senders time to run before the
// producer laps the 128-packet broadcast ring. Never wait on a particular
// receiver: slow or stalled outputs still use their own drop/reconnect path.
#[derive(Default)]
struct Burst {
    start: Option<Instant>,
    count: u8,
}
impl Burst {
    fn needs_break(&mut self, now: Instant) -> bool {
        let start = *self.start.get_or_insert(now);
        self.count += 1;
        if self.count < 24 {
            return false;
        }
        *self = Self::default();
        now.duration_since(start) < Duration::from_millis(10)
    }
}

pub async fn receive(
    mut tcp: TcpStream,
    room: Arc<Room>,
    mut stopping: watch::Receiver<bool>,
) -> Result<()> {
    tcp.set_nodelay(true)?;
    if *stopping.borrow() {
        return Ok(());
    }
    let remaining = tokio::select! {
        _=stopping.changed()=>return Ok(()),
        result=handshake(&mut tcp, PeerType::Server)=>result?,
    };
    let (mut session, initial) =
        ServerSession::new(ServerSessionConfig::new()).map_err(io::Error::other)?;
    let mut events = VecDeque::from(initial);
    let mut permit = None;
    let feed = Feed::new(room.recorder.clone(), None);
    let mut video = video::Video::default();
    let mut outputs = output::Group::new();
    events.extend(session.handle_input(&remaining).map_err(io::Error::other)?);
    let mut buf = [0; 16384];
    let admission = Instant::now();
    let mut burst = Burst::default();
    let mut ended_by_publisher = false;
    let incoming = async {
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
                                outputs.publish(dest.clone(), feed.clone(), switch.subscribe());
                            }
                            crate::monitor::report(serde_json::json!({"source":"publishing"}));
                        }
                        Event::PublishStreamRequested { .. }
                        | Event::ConnectionRequested { .. }
                        | Event::ReleaseStreamRequested { .. }
                        | Event::PlayStreamRequested { .. } => {
                            return Err(io::ErrorKind::PermissionDenied.into());
                        }
                        Event::PublishStreamFinished { .. } if permit.is_some() => {
                            ended_by_publisher = true;
                            return Ok(());
                        }
                        Event::StreamMetadataChanged { metadata, .. } if permit.is_some() => {
                            feed.send(Message::Metadata(metadata))?
                        }
                        Event::VideoDataReceived {
                            timestamp, data, ..
                        } if permit.is_some() => {
                            let accepted = video.accept(data)?;
                            if let Some(packet) = &accepted {
                                feed.external_video(
                                    timestamp.value,
                                    packet.data.clone(),
                                    packet.picture,
                                )?;
                            }
                            crate::monitor::input_video(
                                video.health,
                                accepted
                                    .as_ref()
                                    .filter(|p| p.picture)
                                    .map(|p| p.data.as_ref()),
                            );
                        }
                        Event::AudioDataReceived {
                            timestamp, data, ..
                        } if permit.is_some() => {
                            feed.send(Message::Audio(timestamp.value, data.clone()))?;
                            crate::monitor::input_audio(&data);
                        }
                        _ => (),
                    },
                    _ => (),
                }
                if let Some(id) = accept {
                    events.extend(session.accept_request(id).map_err(io::Error::other)?);
                }
                if permit.is_some()
                    && !room.switches.is_empty()
                    && burst.needs_break(Instant::now())
                {
                    tokio::time::sleep(Duration::from_millis(1)).await;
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
    };
    let result = tokio::select! {
        _=stopping.changed()=>Ok(()),
        result=incoming=>result,
    };
    if permit.is_some() {
        room.recorder.disconnected();
        outputs.finish(result.is_ok()).await;
        let reason = if ended_by_publisher {
            "publisher"
        } else if *stopping.borrow() {
            "operator"
        } else if result.is_ok() {
            "eof"
        } else {
            "error"
        };
        crate::monitor::report(serde_json::json!({"source":"idle","ingest_end":reason}));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_ingest_never_waits_and_a_catch_up_burst_yields_in_small_batches() {
        let start = Instant::now();
        let mut burst = Burst::default();
        for i in 0..240u64 {
            assert!(!burst.needs_break(start + Duration::from_millis(i * 8)));
        }
        let next = start + Duration::from_secs(5);
        for i in 1..=240 {
            assert_eq!(burst.needs_break(next), i % 24 == 0);
        }
        for i in 0..24 {
            assert!(!burst.needs_break(next + Duration::from_millis(i)));
        }
    }
}

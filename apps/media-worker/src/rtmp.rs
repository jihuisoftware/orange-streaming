use bytes::Bytes;
use rml_rtmp::handshake::{Handshake, HandshakeProcessResult, PeerType};
use rml_rtmp::sessions::StreamMetadata;
use std::io;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::broadcast;
use tokio::time::timeout;

pub type Result<T> = io::Result<T>;
pub trait Socket: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Socket for T {}

pub async fn handshake(socket: &mut (impl Socket + ?Sized), peer: PeerType) -> Result<Vec<u8>> {
    timeout(Duration::from_secs(8), async {
        let client = peer == PeerType::Client;
        let mut hs = Handshake::new(peer);
        if client {
            let hello = hs.generate_outbound_p0_and_p1().map_err(io::Error::other)?;
            socket.write_all(&hello).await?;
        }
        let mut buf = [0; 8192];
        loop {
            let n = socket.read(&mut buf).await?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            match hs.process_bytes(&buf[..n]).map_err(io::Error::other)? {
                HandshakeProcessResult::InProgress { response_bytes } => {
                    socket.write_all(&response_bytes).await?
                }
                HandshakeProcessResult::Completed {
                    response_bytes,
                    remaining_bytes,
                } => {
                    socket.write_all(&response_bytes).await?;
                    return Ok(remaining_bytes);
                }
            }
        }
    })
    .await?
}

#[derive(Clone)]
pub enum Message {
    Metadata(StreamMetadata),
    Video(u32, Bytes),
    Audio(u32, Bytes),
}

#[derive(Clone, Default)]
pub struct Headers {
    pub metadata: Option<StreamMetadata>,
    pub video: Option<Bytes>,
    pub audio: Option<Bytes>,
}

impl Headers {
    pub fn update(&mut self, msg: &Message) {
        match msg {
            Message::Metadata(meta) => self.metadata = Some(meta.clone()),
            Message::Audio(_, data)
                if data.first().map(|b| b >> 4) == Some(10) && data.get(1) == Some(&0) =>
            {
                self.audio = Some(data.clone())
            }
            Message::Video(_, data) if data.starts_with(&[0x17, 0]) => {
                self.video = Some(data.clone())
            }
            _ => (),
        }
    }
}

#[derive(Clone)]
pub struct Routed {
    pub enqueued: std::time::Instant,
    pub message: Message,
    pub video_number: Option<u64>,
}
#[derive(Clone)]
pub struct Feed {
    record: bool,
    tx: broadcast::Sender<Routed>,
    video_number: Arc<std::sync::atomic::AtomicU64>,
    want_key: Arc<AtomicBool>,
    headers: Arc<Mutex<Headers>>,
    recorder: Arc<crate::recording::Recorder>,
    canvas: Option<orange_program::canvas::Canvas>,
}

impl Feed {
    pub fn new(
        recorder: Arc<crate::recording::Recorder>,
        canvas: Option<orange_program::canvas::Canvas>,
    ) -> Self {
        Self {
            record: true,
            recorder,
            canvas,
            tx: broadcast::channel(128).0,
            video_number: Default::default(),
            want_key: Default::default(),
            headers: Default::default(),
        }
    }

    /// The network producer must never deliver its AVC, AAC or replay
    /// headers to a recorder served by a separate picture encoder.
    pub fn publish_only(&mut self) {
        self.record = false;
    }
    pub fn recording_video_failed(&self) {
        self.recorder.video_failed();
    }
    pub fn send(&self, msg: Message) -> Result<()> {
        self.dispatch(msg, true, true, None)
    }

    pub fn native_picture(&self, msg: Message, at: u64, recording: &[i16]) -> Result<()> {
        self.dispatch(msg, true, true, Some((at, recording)))
    }
    pub fn external_video(&self, ts: u32, data: Bytes, picture: bool) -> Result<()> {
        self.dispatch(Message::Video(ts, data), true, picture, None)
    }

    pub fn audio(&self, stream: &[Message], recording: Option<&[Message]>) -> Result<()> {
        for packet in stream {
            self.dispatch(packet.clone(), recording.is_none(), false, None)?;
        }
        if self.record
            && let Some(packets) = recording
        {
            let headers = self.headers.lock().expect("feed header lock");
            for packet in packets {
                self.recorder.send(self.canvas, &headers, packet);
            }
        }
        Ok(())
    }
    fn dispatch(
        &self,
        msg: Message,
        include_recorder: bool,
        picture: bool,
        recording: Option<(u64, &[i16])>,
    ) -> Result<()> {
        match &msg {
            Message::Video(_, p) if p.len() < 5 || p[0] & 0x0f != 7 || p[1] > 2 => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "expected FLV AVC video",
                ));
            }
            Message::Audio(_, p) if p.len() < 3 || p[0] >> 4 != 10 || p[1] > 1 => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "expected FLV AAC audio",
                ));
            }
            _ => (),
        }
        if matches!(&msg, Message::Video(_, p) | Message::Audio(_, p) if p.len() > 2*1024*1024) {
            return Err(io::Error::other("media packet exceeds ingest limit"));
        }
        let mut headers = self.headers.lock().expect("feed header lock");
        headers.update(&msg);
        if self.record && include_recorder {
            self.recorder
                .send_frame(self.canvas, &headers, &msg, recording);
        }
        let video_number = (picture && matches!(&msg,Message::Video(_,p) if p.get(1)==Some(&1)))
            .then(|| {
                self.video_number
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            });
        if matches!(&msg,Message::Video(_,p) if p.starts_with(&[0x17,1])) {
            // Serialized with subscribe() by the header lock. An IDR already
            // delivered to all subscribers satisfies every pending request.
            self.want_key.store(false, Ordering::Release);
        }
        let _ = self.tx.send(Routed {
            enqueued: std::time::Instant::now(),
            message: msg,
            video_number,
        });
        Ok(())
    }

    pub fn subscribe(&self) -> (Headers, broadcast::Receiver<Routed>) {
        let headers = self.headers.lock().expect("feed header lock");
        let receiver = self.tx.subscribe();
        if self.canvas.is_some() && self.video_number.load(Ordering::Relaxed) > 0 {
            self.want_key.store(true, Ordering::Release);
        }
        (headers.clone(), receiver)
    }

    #[cfg(windows)]
    pub fn encoder_gap(&self, first: bool) {
        self.video_number.fetch_add(1, Ordering::Relaxed);
        if first && self.record {
            self.recorder.encoder_gap(self.canvas);
        }
    }

    pub fn take_refresh(&self) -> bool {
        self.want_key.swap(false, Ordering::AcqRel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_native_feeds_combine_pending_joins_until_the_next_real_keyframe() {
        for canvas in [None, Some(orange_program::canvas::Canvas::Landscape)] {
            let feed = Feed::new(Arc::new(Default::default()), canvas);
            let _initial = feed.subscribe();
            assert!(!feed.take_refresh());
            let idr = Message::Video(0, Bytes::from_static(&[0x17, 1, 0, 0, 0, 0]));
            feed.send(idr.clone()).unwrap();
            let _second = feed.subscribe();
            let _third = feed.subscribe();
            assert_eq!(feed.take_refresh(), canvas.is_some());
            assert!(!feed.take_refresh());
            let _fourth = feed.subscribe();
            feed.send(idr).unwrap();
            assert!(!feed.take_refresh());
        }
    }
}

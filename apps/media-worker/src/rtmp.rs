use bytes::Bytes;
use rml_rtmp::handshake::{Handshake, HandshakeProcessResult, PeerType};
use rml_rtmp::sessions::StreamMetadata;
use std::io;
use std::sync::{Arc, Mutex};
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
    pub message: Message,
    pub video_number: Option<u64>,
}
#[derive(Clone)]
pub struct Feed {
    tx: broadcast::Sender<Routed>,
    video_number: Arc<std::sync::atomic::AtomicU64>,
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
            recorder,
            canvas,
            tx: broadcast::channel(128).0,
            video_number: Default::default(),
            headers: Default::default(),
        }
    }

    pub fn send(&self, msg: Message) -> Result<()> {
        self.dispatch(msg, true)
    }

    pub fn audio(&self, stream: &[Message], recording: Option<&[Message]>) -> Result<()> {
        for packet in stream {
            self.dispatch(packet.clone(), recording.is_none())?;
        }
        if let Some(packets) = recording {
            let headers = self.headers.lock().expect("feed header lock");
            for packet in packets {
                self.recorder.send(self.canvas, &headers, packet);
            }
        }
        Ok(())
    }
    fn dispatch(&self, msg: Message, include_recorder: bool) -> Result<()> {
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
        if include_recorder {
            self.recorder.send(self.canvas, &headers, &msg);
        }
        let video_number = matches!(&msg,Message::Video(_,p) if p.get(1)==Some(&1)).then(|| {
            self.video_number
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        });
        let _ = self.tx.send(Routed {
            message: msg,
            video_number,
        });
        Ok(())
    }

    pub fn subscribe(&self) -> (Headers, broadcast::Receiver<Routed>) {
        let headers = self.headers.lock().expect("feed header lock");
        (headers.clone(), self.tx.subscribe())
    }
}

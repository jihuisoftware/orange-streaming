//! Hold a short decodable prefix during an external publisher handshake.
//! Every connection attempt owns its subscription and drops it on cancellation.
use crate::rtmp::{Feed, Headers, Message, Routed};
use orange_program::viewing::RelayOpening;
use std::{collections::VecDeque, time::Duration};
use tokio::sync::broadcast::{
    Receiver,
    error::{RecvError, TryRecvError},
};

const MAX_PACKETS: usize = RelayOpening::MAX_PACKETS;
const MAX_BYTES: usize = RelayOpening::MAX_BYTES;
const MAX_AGE: Duration = Duration::from_millis(RelayOpening::MAX_AGE_MS);

pub(super) struct Input {
    pub headers: Headers,
    pub packets: Packets,
}

pub(super) struct Packets {
    live: Receiver<Routed>,
    prefix: VecDeque<Routed>,
    bytes: usize,
}

impl Packets {
    pub fn is_empty(&self) -> bool {
        self.prefix.is_empty() && self.live.is_empty()
    }
    pub fn len(&self) -> usize {
        self.prefix.len() + self.live.len()
    }
    pub async fn recv(&mut self) -> Result<Routed, RecvError> {
        if let Some(next) = self.prefix.pop_front() {
            return Ok(next);
        }
        self.live.recv().await
    }
    pub fn metrics(&self) -> Option<RelayOpening> {
        let first = self.prefix.front()?;
        Some(RelayOpening {
            age_ms: first.enqueued.elapsed().as_millis() as u64,
            packets: self.prefix.len(),
            bytes: self.bytes,
            frames: self
                .prefix
                .iter()
                .filter(|p| p.video_number.is_some())
                .count(),
        })
    }
    fn clear(&mut self) {
        self.prefix.clear();
        self.bytes = 0;
    }
    // Reclaim a complete prediction chain at a time. Keep a later IDR
    // if it and all its dependants are still fresh and within the cap.
    fn advance(&mut self) {
        while let Some(old) = self.prefix.pop_front() {
            if let Message::Video(_, d) | Message::Audio(_, d) = old.message {
                self.bytes -= d.len();
            }
            if self.prefix.front().is_some_and(keyframe) {
                break;
            }
        }
    }
    fn expire(&mut self) {
        while self
            .prefix
            .front()
            .is_some_and(|p| p.enqueued.elapsed() > MAX_AGE)
        {
            self.advance();
        }
    }
}

fn keyframe(p: &Routed) -> bool {
    p.video_number.is_some() && matches!(&p.message,Message::Video(_,d) if d.starts_with(&[0x17,1]))
}

impl Input {
    fn live(feed: &Feed) -> Self {
        let (headers, live) = feed.subscribe();
        Self {
            headers,
            packets: Packets {
                live,
                prefix: VecDeque::new(),
                bytes: 0,
            },
        }
    }

    pub fn prepare(feed: &Feed) -> Option<Self> {
        feed.external().then(|| Self::live(feed))
    }

    fn push(&mut self, packet: Routed) {
        let q = &mut self.packets;
        q.expire();
        let (length, key) = match &packet.message {
            Message::Metadata(_) => {
                self.headers.update(&packet.message);
                return;
            }
            Message::Video(_, data) if data.get(1) == Some(&0) => {
                if self.headers.video.as_ref().is_some_and(|old| old != data) {
                    q.clear();
                }
                self.headers.update(&packet.message);
                return;
            }
            Message::Audio(_, data) if data.get(1) == Some(&0) => {
                if self.headers.audio.as_ref().is_some_and(|old| old != data) {
                    q.clear();
                }
                self.headers.update(&packet.message);
                return;
            }
            Message::Video(_, data) if data.get(1) == Some(&2) => {
                q.clear();
                return;
            }
            Message::Video(_, data) => (
                data.len(),
                keyframe(&packet) && self.headers.video.is_some(),
            ),
            Message::Audio(_, data) => (data.len(), false),
        };
        if packet.enqueued.elapsed() > MAX_AGE || length > MAX_BYTES {
            q.clear();
            return;
        }
        while q.prefix.len() >= MAX_PACKETS || length > MAX_BYTES - q.bytes {
            q.advance();
        }
        if !q.prefix.is_empty() || key {
            q.bytes += length;
            q.prefix.push_back(packet);
        }
    }

    /// Called only while the connect future is pending. A ring overrun
    /// discards all dependencies and snapshots the current codec headers.
    pub async fn collect(early: &mut Option<Self>, feed: &Feed) {
        let Some(input) = early else {
            return std::future::pending().await;
        };
        loop {
            match input.packets.live.recv().await {
                Ok(packet) => input.push(packet),
                Err(RecvError::Lagged(_)) => *input = Self::live(feed),
                Err(RecvError::Closed) => return std::future::pending().await,
            }
        }
    }

    pub fn connected(feed: &Feed, early: Option<Self>) -> Self {
        let Some(mut input) = early else {
            return Self::live(feed);
        };
        // Connect may win before collect is polled. Inspect only the
        // packets already queued at this boundary. Never chase a producer.
        let queued = input.packets.live.len();
        if queued > crate::rtmp::FEED_CAPACITY {
            return Self::live(feed);
        }
        for _ in 0..queued {
            match input.packets.live.try_recv() {
                Ok(packet) => input.push(packet),
                Err(TryRecvError::Empty) => break,
                Err(_) => return Self::live(feed),
            }
        }
        input.packets.expire();
        input
    }
}

#[cfg(test)]
mod tests;

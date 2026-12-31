//! Per-room, bounded asynchronous transport. Only the database lease of
//! the selected session can locate its existing loopback controller.
#[cfg(test)]
mod tests;
use super::{Key, MAX_AGE};
use crate::{production::monitor::now, relay::request};
use eframe::egui;
use orange_program::{
    canvas::Canvas,
    room_monitor::{Mode, Report, Source},
};
use rusqlite::{Connection, OpenFlags, params};
use serde_json::json;
use std::{
    net::SocketAddr,
    sync::mpsc,
    time::{Duration, Instant},
};

pub(super) type Result<T> = std::result::Result<T, &'static str>;
const UNAVAILABLE: &str = "无法连接本机场次，请打开直播中控核对。";
const CHANGED: &str = "场次或控制状态已变化，请重新核对。";
const FORMAT: &str = "未收到兼容的监看数据，请检查媒体进程版本。";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Detail {
    #[default]
    Health,
    Pictures,
    Status,
}
struct Endpoint {
    detail: std::cell::Cell<Detail>,
    address: SocketAddr,
    token: String,
}
impl Endpoint {
    fn existing(key: &Key) -> Result<Self> {
        let dir = orange_sessions::user_data().map_err(|_| UNAVAILABLE)?;
        let db = Connection::open_with_flags(
            dir.join("studio.sqlite3"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(|_| UNAVAILABLE)?;
        db.busy_timeout(Duration::from_millis(300))
            .map_err(|_| UNAVAILABLE)?;
        db.pragma_update(None, "trusted_schema", false)
            .map_err(|_| UNAVAILABLE)?;
        let (port, sealed) = db
            .query_row(
                "SELECT p.input_port,k.sealed FROM broadcasts b
             JOIN room_ports p ON p.room_id=b.room_id JOIN relay_identity k ON k.id=b.room_id
             WHERE b.room_id=?1 AND b.id=?2 AND b.ended IS NULL
             AND length(k.sealed) BETWEEN 1 AND 16384",
                params![key.room, key.session],
                |r| Ok((r.get::<_, u16>(0)?, r.get::<_, Vec<u8>>(1)?)),
            )
            .map_err(|_| CHANGED)?;
        if port == 0 || !port.is_multiple_of(2) {
            return Err(UNAVAILABLE);
        }
        let data = crate::secrets::transform(&sealed, false).map_err(|_| UNAVAILABLE)?;
        let [token, _]: [String; 2] = serde_json::from_slice(&data).map_err(|_| UNAVAILABLE)?;
        if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(UNAVAILABLE);
        }
        Ok(Self {
            address: SocketAddr::from(([127, 0, 0, 1], port + 1)),
            detail: Default::default(),
            token,
        })
    }
    fn read(&self, key: &Key) -> Result<Report> {
        // Negotiate read-only details once per room endpoint. A previous
        // worker closes the socket on an unknown field. Never retry writes.
        let mut detail = self.detail.get();
        let raw = loop {
            let mut cmd =
                json!({"command":"room_monitor","room_id":key.room,"session_id":key.session});
            if detail != Detail::Status {
                cmd["picture_policy"] = true.into();
            }
            if detail == Detail::Health {
                cmd["health"] = true.into();
            }
            match request(self.address, &self.token, cmd) {
                Ok(reply) => break reply.ok_or(UNAVAILABLE)?,
                Err(e) if e.kind() == std::io::ErrorKind::Other => {
                    detail = match detail {
                        Detail::Health => Detail::Pictures,
                        Detail::Pictures => Detail::Status,
                        Detail::Status => return Err(FORMAT),
                    };
                }
                Err(_) => return Err(FORMAT),
            }
        };
        let mut report: Report = serde_json::from_value(raw).map_err(|_| FORMAT)?;
        if detail != Detail::Health {
            report.alerts = None;
            for d in &mut report.outputs {
                d.tracks = None;
            }
        }
        if detail == Detail::Status {
            report.picture_policy = None;
            report.frames.clear();
        }
        if !report.matches(key.room, &key.session) {
            return Err(CHANGED);
        }
        self.detail.set(detail);
        Ok(report)
    }
}

mod ack;
pub(super) use ack::acknowledge;

pub(super) struct Image {
    pub canvas: Canvas,
    pub captured: u64,
    pub sample: u64,
    pub pixels: egui::ColorImage,
}
pub(super) struct Sample {
    pub at: Instant,
    pub report: Report,
    pub pictures: Vec<Image>,
}
impl Sample {
    fn decode(at: Instant, mut report: Report) -> Result<Self> {
        let mut pictures = Vec::new();
        let clock = now();
        for p in std::mem::take(&mut report.frames) {
            if report.accepts(&p, clock)
                && let Some(pixels) = crate::viewing::thumbnail(&p.jpeg, p.canvas)
            {
                pictures.push(Image {
                    canvas: p.canvas,
                    captured: p.captured_ms,
                    sample: p.sample_48k,
                    pixels,
                });
            }
        }
        if at.elapsed() >= MAX_AGE {
            return Err(UNAVAILABLE);
        }
        Ok(Self {
            at,
            report,
            pictures,
        })
    }
}

// One worker and one in-flight read at most per visible tile. Dropping the
// tile closes the request channel. A slow room never holds the other rooms.
pub(super) struct Probe {
    send: mpsc::SyncSender<()>,
    replies: mpsc::Receiver<Result<Sample>>,
    busy: bool,
    last: Option<Instant>,
}
impl Probe {
    pub fn open(key: Key, ctx: egui::Context) -> Self {
        let (send, rx) = mpsc::sync_channel(1);
        let (tx, replies) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut endpoint = None;
            while rx.recv().is_ok() {
                let start = Instant::now();
                let sample = (|| {
                    if endpoint.is_none() {
                        endpoint = Some(Endpoint::existing(&key)?);
                    }
                    let state = endpoint.as_ref().unwrap().read(&key)?;
                    Sample::decode(start, state)
                })();
                if sample.is_err() {
                    endpoint = None;
                }
                if tx.send(sample).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            send,
            replies,
            busy: false,
            last: None,
        }
    }
    pub fn poll(&mut self) -> Option<Result<Sample>> {
        let update = match self.replies.try_recv() {
            Ok(sample) => {
                self.busy = false;
                Some(sample)
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => return Some(Err(UNAVAILABLE)),
        };
        if !self.busy
            && self.last.is_none_or(|t| {
                t.elapsed() >= Duration::from_millis(orange_program::room_monitor::REFRESH_MS)
            })
        {
            if self.send.try_send(()).is_err() {
                return Some(Err(UNAVAILABLE));
            }
            self.busy = true;
            self.last = Some(Instant::now());
        }
        update
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Change {
    pub revision: u64,
    pub cover: bool,
    pub scene: Option<u64>,
}
impl Change {
    pub fn from_report(report: &Report) -> Option<Self> {
        let gate = report.gate?;
        if gate.pending || report.mode == Mode::External || report.source != Source::Publishing {
            return None;
        }
        if gate.active
            && (gate.sample_48k.is_none() || report.scene_pending || gate.fallback || gate.blocked)
        {
            return None;
        }
        Some(Self {
            revision: gate.revision,
            cover: !gate.active,
            scene: gate.active.then_some(report.scene_version).flatten(),
        })
    }
    fn apply(self, key: &Key) -> Result<()> {
        let endpoint = Endpoint::existing(key)?;
        if Self::from_report(&endpoint.read(key)?) != Some(self) {
            return Err(CHANGED);
        }
        let response = request(
            endpoint.address,
            &endpoint.token,
            json!({"command":"set_standby","session_id":key.session,
            "expected":self.revision,"active":self.cover,"scene_version":self.scene}),
        )
        .map_err(|_| CHANGED)?
        .ok_or(UNAVAILABLE)?;
        let revision = response["revision"].as_u64().ok_or(CHANGED)?;
        if self.revision.checked_add(1) != Some(revision) {
            return Err(CHANGED);
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let gate = endpoint.read(key)?.gate.ok_or(CHANGED)?;
            if gate.revision != revision || gate.active != self.cover {
                return Err(CHANGED);
            }
            if !gate.pending && gate.sample_48k.is_some() {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("尚未确认输出画面，请打开直播中控核对。");
            }
            std::thread::sleep(Duration::from_millis(45));
        }
    }
    pub fn submit(self, key: Key, ctx: egui::Context) -> mpsc::Receiver<Result<()>> {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(self.apply(&key));
            ctx.request_repaint();
        });
        rx
    }
}

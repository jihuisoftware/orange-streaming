//! One local request can claim the next programme frame. The render thread
//! copies pixels into a prepared buffer and never waits for a reader or disk.
use crate::ingest::Room;
use orange_program::{
    canvas::Canvas,
    monitor_feed::{Still, StillHeader},
};
use std::{
    io,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::AsyncWriteExt,
    net::TcpStream,
    sync::{Semaphore, oneshot, watch},
    time::timeout,
};

#[cfg(test)]
mod tests;

pub(crate) struct Slot {
    busy: Semaphore,
    armed: AtomicBool,
    next: Mutex<Option<Shot>>,
}

impl Default for Slot {
    fn default() -> Self {
        Self {
            busy: Semaphore::new(1),
            armed: AtomicBool::new(false),
            next: Mutex::default(),
        }
    }
}

pub(crate) struct Shot {
    pub(crate) canvas: Canvas,
    buffer: Vec<u8>,
    reply: oneshot::Sender<(u64, Vec<u8>)>,
}

impl Shot {
    pub(crate) fn submit(mut self, at: u64, rgba: &[u8]) {
        if !self.reply.is_closed() && self.buffer.len() == rgba.len() {
            self.buffer.copy_from_slice(rgba);
            let _ = self.reply.send((at, self.buffer));
        }
    }
}

impl Slot {
    fn arm(&self, request: Still, len: usize) -> oneshot::Receiver<(u64, Vec<u8>)> {
        let (reply, rx) = oneshot::channel();
        let shot = Shot {
            canvas: request.canvas,
            buffer: vec![0; len],
            reply,
        };
        *self.next.lock().unwrap() = Some(shot);
        self.armed.store(true, Ordering::Release);
        rx
    }

    // Called once at the start of a programme tick, before painting any
    // canvas. A request during composition waits for the following tick.
    pub(crate) fn begin_frame(&self) -> Option<Shot> {
        if !self.armed.load(Ordering::Acquire) {
            return None;
        }
        let mut slot = self.next.try_lock().ok()?;
        self.armed.store(false, Ordering::Release);
        slot.take()
    }

    fn cancel(&self) {
        let mut slot = self.next.lock().unwrap();
        self.armed.store(false, Ordering::Release);
        slot.take();
    }
}

pub(crate) fn canvases(room: &Room) -> Vec<Canvas> {
    let cfg = &room.config;
    [Canvas::Landscape, Canvas::Portrait]
        .into_iter()
        .filter(|&c| {
            room.local_standby
                && cfg.session.is_some()
                && cfg.has_canvas(c)
                && (cfg.clean_canvas() != Some(c)
                    || cfg
                        .destinations
                        .iter()
                        .any(|d| d.canvas.unwrap_or_default() == c))
        })
        .collect()
}

fn allowed(room: &Room, request: Still) -> bool {
    room.standby
        .permit()
        .is_ok_and(|s| s.revision() == request.standby)
        && room
            .scenes
            .as_ref()
            .map_or(request.cover.is_none(), |scenes| {
                scenes.still_allowed(request.cover)
            })
        && crate::monitor::accepts_native_cues()
}

pub(crate) async fn serve(
    mut socket: TcpStream,
    room: &Room,
    request: Still,
    stop: &watch::Sender<bool>,
) -> io::Result<()> {
    let slot = &room.listen.still;
    let Ok(_permit) = slot.busy.try_acquire() else {
        return socket.write_all(b"{\"error\":\"still busy\"}\n").await;
    };
    let Some(session) = &room.config.session else {
        return Err(io::ErrorKind::PermissionDenied.into());
    };
    if *stop.borrow() || !canvases(room).contains(&request.canvas) || !allowed(room, request) {
        return socket
            .write_all(b"{\"error\":\"still unavailable\"}\n")
            .await;
    }
    let resolution = room.config.video.resolution;
    let (w, h) = resolution.size(request.canvas);
    let receiver = slot.arm(request, (w * h * 4) as usize);
    let result = timeout(Duration::from_secs(2), receiver).await;
    slot.cancel();
    let Ok(Ok((sample_48k, pixels))) = result else {
        return socket
            .write_all(b"{\"error\":\"no programme frame\"}\n")
            .await;
    };
    if *stop.borrow() || !allowed(room, request) {
        return socket.write_all(b"{\"error\":\"still changed\"}\n").await;
    }
    let header = StillHeader {
        session_id: session.id.clone(),
        request,
        resolution,
        sample_48k,
    };
    let mut data = serde_json::to_vec(&header)?;
    data.push(b'\n');
    // The permit covers the entire write, including a stalled local reader.
    timeout(Duration::from_secs(2), async {
        socket.write_all(&data).await?;
        socket.write_all(&pixels).await
    })
    .await?
}

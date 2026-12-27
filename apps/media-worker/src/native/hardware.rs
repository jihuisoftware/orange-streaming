//! One MTA thread per selected hardware canvas. The worker owns no feed:
//! only the programme thread may publish a result from the current tick.
use super::*;
use orange_program::video::Profile;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError};
use std::time::Instant as Wall;

struct Request {
    pixels: Vec<u8>,
    sample: u64,
    key: bool,
}

enum Reply {
    Ready(Message),
    Encoded(Vec<u8>, Message),
    Failed,
}

#[derive(PartialEq, Eq)]
enum Phase {
    Idle,
    Submitted,
    Late,
    Restarting,
    Closed,
}

#[cfg(test)]
pub(crate) static INJECT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn encode(enc: &mut VideoEncoder, request: &Request, _canvas: Canvas) -> Result<Message> {
    #[cfg(test)]
    if _canvas == Canvas::Portrait {
        match INJECT.swap(0, std::sync::atomic::Ordering::SeqCst) {
            1 => std::thread::sleep(Duration::from_millis(480)),
            2 => return Err("test device removed".into()),
            _ => {}
        }
    }
    let mut packets = enc.hardware_frame(&request.pixels, request.sample, request.key)?;
    if packets.len() != 1 {
        return Err("hardware frame missing".into());
    }
    Ok(packets.remove(0))
}

fn run(profile: Profile, canvas: Canvas, input: Receiver<Request>, output: SyncSender<Reply>) {
    let (w, h) = profile.resolution.size(canvas);
    let mut initial = true;
    let mut backoff = Duration::from_millis(250);
    loop {
        if !initial {
            // Disconnect wakes the backoff immediately on stop. A device that is
            // still hung is never replaced with an accumulating set of threads.
            if !matches!(input.recv_timeout(backoff), Err(RecvTimeoutError::Timeout)) {
                return;
            }
            backoff = (backoff * 2).min(Duration::from_secs(4));
        }
        let opened = VideoEncoder::new(w, h, &profile).and_then(|encoder| {
            if !encoder.hardware() {
                return Err("expected hardware video encoder".into());
            }
            Ok((encoder.header()?, encoder))
        });
        let (header, mut encoder) = match opened {
            Ok(pair) => pair,
            Err(_) if initial => return,
            Err(_) => continue,
        };
        if output.send(Reply::Ready(header)).is_err() {
            return;
        }
        initial = false;
        loop {
            let Ok(request) = input.recv() else {
                return;
            };
            match encode(&mut encoder, &request, canvas) {
                Ok(packet) => {
                    backoff = Duration::from_millis(250);
                    if output.send(Reply::Encoded(request.pixels, packet)).is_err() {
                        return;
                    }
                }
                Err(_) => {
                    if output.send(Reply::Failed).is_err() {
                        return;
                    }
                    break;
                }
            }
        }
    }
}

pub(super) struct Lane {
    canvas: Canvas,
    input: SyncSender<Request>,
    output: Receiver<Reply>,
    phase: Phase,
    pixels: Vec<u8>,
    header: Message,
    gap: Option<Wall>,
    cause: &'static str,
    missed: u64,
    count: u64,
    last_ms: u64,
}
impl Lane {
    pub fn open(profile: &Profile, canvas: Canvas) -> Result<Self> {
        let (input, requests) = mpsc::sync_channel(1);
        let (results, output) = mpsc::sync_channel(1);
        let settings = profile.clone();
        std::thread::Builder::new()
            .name(format!("h264-{}", canvas.key()))
            .spawn(move || run(settings, canvas, requests, results))?;
        let Ok(Reply::Ready(header)) = output.recv_timeout(Duration::from_secs(10)) else {
            return Err("无法打开所选硬件编码器，请重新检查全部画幅".into());
        };
        Ok(Self {
            canvas,
            input,
            output,
            phase: Phase::Idle,
            pixels: vec![],
            header,
            gap: None,
            cause: "",
            missed: 0,
            count: 0,
            last_ms: 0,
        })
    }
    pub fn header(&self) -> Message {
        self.header.clone()
    }
    pub fn begin(&mut self, pixels: &[u8], sample: u64, key: bool) {
        if matches!(self.phase, Phase::Late | Phase::Restarting) {
            self.phase = match self.output.try_recv() {
                Ok(Reply::Ready(header)) => {
                    self.header = header;
                    Phase::Idle
                }
                // The caller already discarded this tick. Recycle its allocation
                // without publishing old picture or sound, even after a cut.
                Ok(Reply::Encoded(buf, _)) => {
                    self.pixels = buf;
                    Phase::Idle
                }
                Ok(Reply::Failed) => Phase::Restarting,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Phase::Closed,
            };
        }
        if self.phase != Phase::Idle {
            return;
        }
        let mut buf = std::mem::take(&mut self.pixels);
        buf.clear();
        buf.extend_from_slice(pixels);
        let request = Request {
            pixels: buf,
            sample,
            key: key || self.gap.is_some(),
        };
        self.phase = if self.input.try_send(request).is_ok() {
            Phase::Submitted
        } else {
            Phase::Closed
        };
    }
    fn current(&mut self, until: Wall) -> Option<Message> {
        if self.phase != Phase::Submitted {
            return None;
        }
        self.phase = match self
            .output
            .recv_timeout(until.saturating_duration_since(Wall::now()))
        {
            Ok(Reply::Encoded(buf, packet)) => {
                self.pixels = buf;
                self.phase = Phase::Idle;
                if self.gap.is_some()
                    && !matches!(&packet,Message::Video(_,p) if p.starts_with(&[0x17,1]))
                {
                    return None;
                }
                return Some(packet);
            }
            Ok(Reply::Failed) => Phase::Restarting,
            Err(RecvTimeoutError::Timeout) => Phase::Late,
            _ => Phase::Closed,
        };
        None
    }
    pub fn status(&self) -> serde_json::Value {
        json!({"canvas":self.canvas,"cause":self.cause,"gaps":self.count,"skipped":self.missed,
            "recovering":self.gap.is_some(),"closed":self.phase==Phase::Closed,
            "duration_ms":self.gap.map_or(self.last_ms,|t|t.elapsed().as_millis() as u64)})
    }
    pub fn finish(&mut self, until: Wall, feed: &Feed, at: u64, pcm: &[i16]) -> Result<bool> {
        let Some(packet) = self.current(until) else {
            let first = self.gap.is_none();
            feed.encoder_gap(first);
            self.missed += 1;
            if first {
                self.cause = match self.phase {
                    Phase::Late => "timeout",
                    Phase::Restarting => "encoder_error",
                    Phase::Closed => "closed",
                    _ => "no_keyframe",
                };
                self.gap = Some(Wall::now());
                self.count += 1;
                monitor::report(json!({"encoder_event":self.status()}));
            }
            return Ok(false);
        };
        if let Some(start) = self.gap.take() {
            if let (Message::Video(ts, _), Message::Video(_, header)) = (&packet, &self.header) {
                feed.send(Message::Video(*ts, header.clone()))?;
            }
            feed.native_picture(packet, at, pcm)?;
            self.last_ms = start.elapsed().as_millis() as u64;
            monitor::report(json!({"encoder_event":self.status()}));
        } else {
            feed.native_picture(packet, at, pcm)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(key: bool, ts: u32) -> Message {
        Message::Video(
            ts,
            vec![if key { 0x17 } else { 0x27 }, 1, 0, 0, 0, 1].into(),
        )
    }
    fn fixture() -> (Lane, Receiver<Request>, SyncSender<Reply>) {
        let (input, worker) = mpsc::sync_channel(1);
        let (reply, output) = mpsc::sync_channel(1);
        (
            Lane {
                canvas: Canvas::Portrait,
                input,
                output,
                phase: Phase::Idle,
                pixels: vec![],
                header: Message::Video(0, vec![0x17, 0, 0, 0, 0].into()),
                gap: None,
                cause: "",
                missed: 0,
                count: 0,
                last_ms: 0,
            },
            worker,
            reply,
        )
    }
    #[test]
    fn stalled_worker_gets_no_backlog_and_only_a_new_idr_is_accepted() {
        let (mut lane, worker, reply) = fixture();
        lane.begin(&[1], 0, false);
        let old = worker.recv().unwrap();
        assert!(lane.current(Wall::now()).is_none());
        lane.gap = Some(Wall::now());
        for i in 1..100 {
            lane.begin(&[2], 1920 * i, false);
            assert!(worker.try_recv().is_err());
            assert!(lane.current(Wall::now()).is_none());
        }
        reply
            .send(Reply::Encoded(old.pixels, frame(true, 0)))
            .unwrap();
        lane.begin(&[3], 192000, false);
        let new = worker.recv().unwrap();
        assert!(new.key && new.sample == 192000 && new.pixels == [3]);
        reply
            .send(Reply::Encoded(new.pixels, frame(false, 4000)))
            .unwrap();
        assert!(lane.current(Wall::now()).is_none());
        lane.begin(&[4], 193920, false);
        let next = worker.recv().unwrap();
        assert!(next.key);
        reply
            .send(Reply::Encoded(next.pixels, frame(true, 4040)))
            .unwrap();
        assert!(matches!(
            lane.current(Wall::now()),
            Some(Message::Video(4040, _))
        ));
    }
    #[test]
    fn failed_encoder_waits_for_new_headers_and_handles_thread_loss() {
        let (mut lane, worker, reply) = fixture();
        lane.begin(&[0], 0, false);
        worker.recv().unwrap();
        reply.send(Reply::Failed).unwrap();
        assert!(lane.current(Wall::now()).is_none());
        lane.gap = Some(Wall::now());
        lane.begin(&[1], 1920, false);
        assert!(worker.try_recv().is_err());
        reply
            .send(Reply::Ready(Message::Video(0, vec![0x17, 0, 42].into())))
            .unwrap();
        lane.begin(&[2], 3840, false);
        assert!(worker.recv().unwrap().key);
        assert!(matches!(lane.header(),Message::Video(_,p) if p[2]==42));
        drop(reply);
        assert!(lane.current(Wall::now()).is_none());
        assert_eq!(lane.status()["closed"], true);
    }
}

pub(crate) mod still;
use orange_program::{
    canvas::Canvas,
    monitor_feed::{self, SAMPLES, Tap},
};
use std::{
    io,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::AsyncWriteExt,
    net::TcpStream,
    sync::{Semaphore, broadcast},
    time::timeout,
};

#[derive(Clone)]
struct Packet {
    tap: Tap,
    data: Arc<[u8]>,
}
pub struct Hub {
    pub(crate) still: still::Slot,
    channels: [[broadcast::Sender<Packet>; 3]; 2],
    slots: Semaphore,
}
impl Hub {
    pub fn new() -> Self {
        Self {
            still: still::Slot::default(),
            channels: std::array::from_fn(|_| std::array::from_fn(|_| broadcast::channel(4).0)),
            slots: Semaphore::new(2),
        }
    }
    fn channel(&self, canvas: Canvas, tap: Tap) -> &broadcast::Sender<Packet> {
        let bus = match tap {
            Tap::Monitor => 0,
            Tap::Stream => 1,
            Tap::Recording { .. } => 2,
        };
        &self.channels[canvas as usize][bus]
    }
    pub fn publish(
        &self,
        canvas: Canvas,
        tap: Tap,
        sample: u64,
        pcm: &[i16; SAMPLES],
        rgba: &[u8],
        (w, h): (u32, u32),
    ) {
        let channel = self.channel(canvas, tap);
        if channel.receiver_count() == 0 {
            return;
        }
        let captured = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let jpeg = if sample.is_multiple_of(2 * SAMPLES as u64) {
            crate::monitor::thumbnail(rgba, w, h)
        } else {
            None
        };
        let bytes =
            monitor_feed::encode(sample, captured, pcm, jpeg.as_deref().unwrap_or_default());
        let _ = channel.send(Packet {
            tap,
            data: bytes.into(),
        });
    }
    pub async fn serve(
        &self,
        mut socket: TcpStream,
        session: &str,
        canvas: Canvas,
        loopback: Option<&str>,
        tap: Tap,
        recorder: &crate::recording::Recorder,
    ) -> io::Result<()> {
        let Ok(_slot) = self.slots.try_acquire() else {
            return socket.write_all(b"{\"error\":\"monitor busy\"}\n").await;
        };
        socket.set_nodelay(true)?;
        let current =
            || !matches!(tap, Tap::Recording { .. }) || recorder.monitor_tap(canvas) == Some(tap);
        if !current() {
            return socket
                .write_all(b"{\"error\":\"recording changed\"}\n")
                .await;
        }
        let mut header = serde_json::json!({"monitor":monitor_feed::VERSION,"session_id":session,"canvas":canvas,"rate":monitor_feed::RATE,"block_samples":SAMPLES,"loopback":loopback});
        if tap != Tap::Monitor {
            header["tap"] = serde_json::json!(tap);
        }
        let mut rx = self.channel(canvas, tap).subscribe();
        let mut check = tokio::time::interval(Duration::from_millis(100));
        timeout(
            Duration::from_secs(1),
            socket.write_all(format!("{header}\n").as_bytes()),
        )
        .await??;
        // On lag, resume via a fresh subscription rather than replaying old speech.
        loop {
            tokio::select! {
                ready=socket.readable()=>{
                    ready?;
                    match socket.try_read(&mut [0;1]){
                        Ok(_) => break,
                        Err(e) if e.kind()==io::ErrorKind::WouldBlock=>continue,
                        Err(e)=>return Err(e),
                    }
                }
                _=check.tick(), if matches!(tap,Tap::Recording{..})=>{
                    if !current(){break;}
                }
                block=rx.recv()=>{
                    let Ok(block)=block else{break;};
                    if block.tap!=tap || !current(){break;}
                    timeout(Duration::from_millis(250),socket.write_all(&block.data)).await??;
                }
            }
        }
        Ok(())
    }
}

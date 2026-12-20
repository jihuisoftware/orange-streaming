use orange_program::{
    canvas::Canvas,
    monitor_feed::{self, SAMPLES},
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

pub struct Hub {
    wide: broadcast::Sender<Arc<[u8]>>,
    tall: broadcast::Sender<Arc<[u8]>>,
    slots: Semaphore,
}
impl Hub {
    pub fn new() -> Self {
        Self {
            wide: broadcast::channel(4).0,
            tall: broadcast::channel(4).0,
            slots: Semaphore::new(2),
        }
    }
    fn channel(&self, canvas: Canvas) -> &broadcast::Sender<Arc<[u8]>> {
        match canvas {
            Canvas::Landscape => &self.wide,
            Canvas::Portrait => &self.tall,
        }
    }
    pub fn publish(
        &self,
        canvas: Canvas,
        sample: u64,
        pcm: &[i16; SAMPLES],
        rgba: &[u8],
        (w, h): (u32, u32),
    ) {
        let channel = self.channel(canvas);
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
        let _ = channel.send(bytes.into());
    }
    pub async fn serve(
        &self,
        mut socket: TcpStream,
        session: &str,
        canvas: Canvas,
        loopback: Option<&str>,
    ) -> io::Result<()> {
        let Ok(_slot) = self.slots.try_acquire() else {
            return socket.write_all(b"{\"error\":\"monitor busy\"}\n").await;
        };
        socket.set_nodelay(true)?;
        let header = serde_json::json!({"monitor":monitor_feed::VERSION,"session_id":session,"canvas":canvas,"rate":monitor_feed::RATE,"block_samples":SAMPLES,"loopback":loopback});
        let mut rx = self.channel(canvas).subscribe();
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
                block=rx.recv()=>{
                    let Ok(block)=block else{break;};
                    timeout(Duration::from_millis(250),socket.write_all(&block)).await??;
                }
            }
        }
        Ok(())
    }
}

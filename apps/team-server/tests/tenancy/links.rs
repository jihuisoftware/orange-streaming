//! The controlled receivers are normally single-client. Put an independent
//! loopback meter ahead of each one so a competing publisher cannot be
//! hidden by FFmpeg accepting only one socket. No packet contents are kept.
use serde_json::{Value, json};
use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};

#[derive(Default)]
struct Counts {
    open: u32,
    peak: u32,
    attempts: u32,
    completed: u32,
    last_close: Option<Instant>,
    gaps: Vec<Duration>,
}
pub(super) struct Link {
    pub addr: SocketAddr,
    counts: Arc<Mutex<Counts>>,
    listener: JoinHandle<()>,
}
impl Drop for Link {
    fn drop(&mut self) {
        self.listener.abort();
    }
}
impl Link {
    pub async fn new(backend: SocketAddr) -> Self {
        assert!(backend.ip().is_loopback());
        let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        let counts = Arc::new(Mutex::new(Counts::default()));
        let connections = counts.clone();
        let listener = tokio::spawn(async move {
            let mut tasks = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    ready=socket.accept()=>{
                        let (mut publisher,client)=ready.unwrap();
                        assert!(client.ip().is_loopback());
                        let meter=connections.clone();
                        {
                            let mut m=meter.lock().unwrap();
                            m.attempts+=1;
                            m.open+=1;
                            m.peak=m.peak.max(m.open);
                            if let Some(last)=m.last_close{m.gaps.push(last.elapsed());}
                        }
                        tasks.spawn(async move{
                            if let Ok(mut sink)=TcpStream::connect(backend).await{
                                let _=publisher.set_nodelay(true);
                                let _=sink.set_nodelay(true);
                                let _=copy_bidirectional(&mut publisher,&mut sink).await;
                            }
                            drop(publisher);
                            let mut m=meter.lock().unwrap();
                            m.open-=1;
                            m.completed+=1;
                            m.last_close=Some(Instant::now());
                        });
                    },
                    Some(res)=tasks.join_next()=>res.unwrap(),
                }
            }
        });
        Self {
            addr,
            counts,
            listener,
        }
    }
    pub fn reset(&self) {
        let mut m = self.counts.lock().unwrap();
        assert_eq!(m.open, 0);
        *m = Counts::default();
    }
    pub fn summary(&self, index: usize) -> Value {
        self.expect_connections(index, if index < 2 { 2 } else { 1 })
    }
    pub fn expect_connections(&self, index: usize, count: u32) -> Value {
        let m = self.counts.lock().unwrap();
        assert_eq!(m.open, 0);
        assert_eq!(
            m.peak, 1,
            "overlapping publisher connections on target {index}"
        );
        assert_eq!(m.attempts, m.completed);
        assert_eq!(m.attempts, count, "unexpected reconnect on target {index}");
        json!({"output":index,"connections":m.attempts,"peak_concurrent":m.peak,
               "gap_ms":m.gaps.first().map(|n|n.as_millis())})
    }
}

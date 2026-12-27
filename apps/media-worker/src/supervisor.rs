//! Supervised publishing is permitted only until the last accepted deadline.
//! Guard the raw socket below TLS as well as running a process watchdog: a
//! suspended sender may wake up before the watchdog gets a chance to run.
use orange_program::team::PUBLISH_LEASE_MS;
use std::{
    io,
    pin::Pin,
    sync::{Arc, Mutex, OnceLock},
    task::{Context, Poll},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

pub type Lease = Arc<Mutex<Deadline>>;
static ACTIVE: OnceLock<Lease> = OnceLock::new();
pub fn has_lease() -> bool {
    ACTIVE.get().is_some()
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Renew {
    lease_until_ms: u64,
    #[serde(default)]
    preview_canvases: Vec<orange_program::canvas::Canvas>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Initial {
    pub config: crate::config::Config,
    pub lease_until_ms: u64,
    #[serde(default)]
    pub lease_protocol: Option<u8>,
}
pub(crate) fn allows_command(until: u64) -> bool {
    let now = wall_ms();
    now > 0 && now < until && ACTIVE.get().is_some_and(active)
}
fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
pub struct Deadline {
    issued: u64,
    until: u64,
    limit: Instant,
    expired: bool,
}
impl Deadline {
    fn new(until: u64, now: u64, clock: Instant) -> io::Result<Self> {
        let left = until.saturating_sub(now);
        if now == 0 || left == 0 || left > PUBLISH_LEASE_MS {
            return Err(io::Error::other("invalid playout lease"));
        }
        Ok(Self {
            issued: now,
            until,
            limit: clock + Duration::from_millis(left),
            expired: false,
        })
    }
    fn live(&mut self, now: u64, clock: Instant) -> bool {
        // Enforce the earlier clock. A local clock correction cannot
        // revive an expired generation, even if a pipe write was buffered.
        self.expired |= now < self.issued || now >= self.until || clock >= self.limit;
        !self.expired
    }
    fn extend(&mut self, until: u64, now: u64, clock: Instant) -> bool {
        if !self.live(now, clock) || until <= self.until {
            return false;
        }
        let Ok(next) = Self::new(until, now, clock) else {
            return false;
        };
        *self = next;
        true
    }
}
fn active(lease: &Lease) -> bool {
    lease
        .lock()
        .is_ok_and(|mut d| d.live(wall_ms(), Instant::now()))
}
pub fn watchdog(ms: u64) -> io::Result<Lease> {
    let initial = Deadline::new(ms, wall_ms(), Instant::now())?;
    let lease = Arc::new(Mutex::new(initial));
    ACTIVE
        .set(lease.clone())
        .map_err(|_| io::Error::other("duplicate playout lease"))?;
    let timer = lease.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(100));
            if !active(&timer) {
                std::process::exit(75);
            }
        }
    });
    Ok(lease)
}
pub fn renew(lease: &Lease, renew: Renew) {
    if lease
        .lock()
        .is_ok_and(|mut d| d.extend(renew.lease_until_ms, wall_ms(), Instant::now()))
    {
        crate::monitor::supervised_previews(renew.preview_canvases);
    }
}

pub struct Guarded<T> {
    inner: T,
    lease: Option<Lease>,
}
impl<T> Guarded<T> {
    pub fn wrap(inner: T) -> Self {
        Self {
            inner,
            lease: ACTIVE.get().cloned(),
        }
    }
    fn check(&self) -> io::Result<()> {
        if self.lease.as_ref().is_some_and(|l| !active(l)) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "playout lease expired",
            ));
        }
        Ok(())
    }
}
impl<T: AsyncRead + Unpin> AsyncRead for Guarded<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        self.check()?;
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}
impl<T: AsyncWrite + Unpin> AsyncWrite for Guarded<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.check()?;
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.check()?;
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.check()?;
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[test]
    fn expired_reordered_and_oversize_renewals_never_extend_ownership() {
        let t = Instant::now();
        assert!(Deadline::new(1000, 1000, t).is_err());
        assert!(Deadline::new(7001, 1000, t).is_err());
        let mut d = Deadline::new(7000, 1000, t).unwrap();
        assert!(d.extend(7400, 1500, t + Duration::from_millis(500)));
        assert!(!d.extend(7300, 1550, t + Duration::from_millis(550)));
        assert!(!d.extend(10000, 1700, t + Duration::from_millis(700)));
        assert!(d.live(7399, t + Duration::from_millis(6399)));
        assert!(!d.live(7400, t + Duration::from_millis(6399)));
        assert!(!d.extend(13300, 7300, t + Duration::from_millis(6399)));
        let mut d = Deadline::new(7000, 1000, t).unwrap();
        assert!(!d.live(1100, t + Duration::from_secs(6)));
        let mut d = Deadline::new(7000, 1000, t).unwrap();
        assert!(!d.live(999, t));
    }
    #[tokio::test]
    async fn a_backpressured_write_is_rechecked_on_wake_before_any_more_bytes_leave() {
        let (a, mut b) = tokio::io::duplex(1);
        let now = wall_ms();
        let lease = Arc::new(Mutex::new(
            Deadline::new(now + 5000, now, Instant::now()).unwrap(),
        ));
        let mut socket = Guarded {
            inner: a,
            lease: Some(lease.clone()),
        };
        socket.write_all(&[1]).await.unwrap();
        let mut write = Box::pin(socket.write_all(&[2]));
        assert!(std::future::poll_fn(|cx| Poll::Ready(write.as_mut().poll(cx).is_pending())).await);
        lease.lock().unwrap().limit = Instant::now();
        assert_eq!(b.read_u8().await.unwrap(), 1);
        assert_eq!(write.await.unwrap_err().kind(), io::ErrorKind::TimedOut);
        drop(socket);
        let mut extra = vec![];
        b.read_to_end(&mut extra).await.unwrap();
        assert!(extra.is_empty());
    }
}

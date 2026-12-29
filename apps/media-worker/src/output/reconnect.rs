//! A one-shot reconnect belongs to a single published RTMP connection.
//! It must never carry across attempts, a disabled route or an ingest restart.
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicI64, Ordering},
};
use tokio::sync::oneshot;

#[derive(Clone, Default)]
pub(super) struct Slot(Arc<Mutex<Option<Offer>>>);
struct Offer {
    id: i64,
    interrupt: oneshot::Sender<()>,
}

pub(super) struct Attempt {
    slot: Slot,
    pub id: i64,
    interrupt: Option<oneshot::Sender<()>>,
}
impl Slot {
    pub fn begin(&self) -> (Attempt, oneshot::Receiver<()>) {
        static NEXT: AtomicI64 = AtomicI64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        (
            Attempt {
                slot: self.clone(),
                id,
                interrupt: Some(tx),
            },
            rx,
        )
    }
    pub fn current(&self) -> Option<i64> {
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .filter(|v| !v.interrupt.is_closed())
            .map(|v| v.id)
    }
    pub fn request(&self, expected: i64) -> bool {
        self.0
            .lock()
            .unwrap()
            .take_if(|v| v.id == expected)
            .is_some_and(|v| v.interrupt.send(()).is_ok())
    }
    pub fn clear(&self) {
        self.0.lock().unwrap().take();
    }
}
impl Attempt {
    /// Only the first successful media write can arm an attempt. Neither
    /// handshake traffic nor a later rate report can grant a second request.
    pub fn published(&mut self) {
        if let Some(interrupt) = self.interrupt.take() {
            let mut slot = self.slot.0.lock().unwrap();
            if slot.as_ref().is_none_or(|v| v.id < self.id) {
                *slot = Some(Offer {
                    id: self.id,
                    interrupt,
                });
            }
        }
    }
}
impl Drop for Attempt {
    fn drop(&mut self) {
        self.slot.0.lock().unwrap().take_if(|v| v.id == self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::super::Switch;
    #[tokio::test]
    async fn reconnect_needs_media_and_cannot_reach_a_sibling_or_replacement() {
        let one = Switch::default();
        let other = Switch::default();
        let a = one.subscribe();
        let b = other.subscribe();
        let (mut live, rx) = a.reconnect.begin();
        let (mut sibling, mut unrelated) = b.reconnect.begin();
        assert!(!one.reconnect(live.id));
        assert_eq!(one.reconnect_for(), None);
        live.published();
        sibling.published();
        assert!(!one.reconnect(sibling.id));
        assert!(one.reconnect(live.id));
        rx.await.unwrap();
        live.published();
        assert!(!one.reconnect(live.id));
        assert!(unrelated.try_recv().is_err());
        let (mut fresh, mut signal) = a.reconnect.begin();
        fresh.published();
        assert!(!one.reconnect(live.id));
        drop(live);
        assert_eq!(one.reconnect_for(), Some(fresh.id));
        one.set(false);
        one.set(true);
        assert!(signal.try_recv().is_err());
        assert!(!one.reconnect(fresh.id));
        assert!(other.reconnect(sibling.id));
        unrelated.await.unwrap();
    }
    #[test]
    fn dropped_connections_expire_even_when_the_route_stays_enabled() {
        let output = Switch::default();
        let c = output.subscribe();
        let (mut old, _rx) = c.reconnect.begin();
        old.published();
        let stale = old.id;
        drop(old);
        assert_eq!(output.reconnect_for(), None);
        assert!(!output.reconnect(stale));
        assert!(output.enabled());
    }
}

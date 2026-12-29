//! A retry may shorten exactly one pending delay. It cannot interrupt a
//! connection attempt, stop media, or carry over to a replacement publisher.
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{oneshot, watch};

pub struct Switch {
    enabled: watch::Sender<bool>,
    delay: Delay,
    reconnect: super::reconnect::Slot,
}

pub struct Control {
    pub(super) enabled: watch::Receiver<bool>,
    pub(super) delay: Delay,
    pub(super) reconnect: super::reconnect::Slot,
}

impl Default for Switch {
    fn default() -> Self {
        Self {
            enabled: watch::channel(true).0,
            delay: Delay::default(),
            reconnect: Default::default(),
        }
    }
}

impl Switch {
    pub fn enabled(&self) -> bool {
        *self.enabled.borrow()
    }

    pub fn subscribe(&self) -> Control {
        Control {
            enabled: self.enabled.subscribe(),
            delay: self.delay.clone(),
            reconnect: self.reconnect.clone(),
        }
    }

    pub fn set(&self, enabled: bool) {
        self.enabled.send_if_modified(|old| {
            let changed = *old != enabled;
            *old = enabled;
            changed
        });
        if !enabled {
            self.delay.0.lock().unwrap().take();
            self.reconnect.clear();
        }
    }

    pub fn reconnect_for(&self) -> Option<i64> {
        if !*self.enabled.borrow() {
            return None;
        }
        self.reconnect.current()
    }
    pub fn reconnect(&self, expected: i64) -> bool {
        let enabled = self.enabled.borrow();
        *enabled && expected > 0 && self.reconnect.request(expected)
    }

    pub fn pending(&self) -> Option<(u64, u64)> {
        if !*self.enabled.borrow() {
            return None;
        }
        let slot = self.delay.0.lock().unwrap();
        let wait = slot.as_ref()?;
        let remaining = wait.until.checked_duration_since(Instant::now())?;
        (!wait.wake.is_closed()).then_some((wait.id, remaining.as_millis() as u64))
    }

    pub fn retry(&self, expected: u64) -> bool {
        let enabled = self.enabled.borrow();
        if !*enabled {
            return false;
        }
        let mut slot = self.delay.0.lock().unwrap();
        slot.take_if(|w| w.id == expected && Instant::now() < w.until)
            .is_some_and(|w| w.wake.send(()).is_ok())
    }
}

struct Pending {
    id: u64,
    until: Instant,
    wake: oneshot::Sender<()>,
}

#[derive(Default, Clone)]
pub(super) struct Delay(Arc<Mutex<Option<Pending>>>);
impl Delay {
    pub(super) async fn wait(&self, duration: Duration) {
        // Unique even across two targets with the same retry count, or a
        // fresh external feed in the same session.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let until = Instant::now() + duration;
        let (wake, rx) = oneshot::channel();
        *self.0.lock().unwrap() = Some(Pending { id, until, wake });
        let _ = tokio::time::timeout_at(until.into(), rx).await;
        self.0.lock().unwrap().take_if(|w| w.id == id);
    }
}

#[derive(Default)]
pub(super) struct Backoff(u8);
impl Backoff {
    pub(super) fn reset(&mut self) {
        self.0 = 0;
    }
    pub(super) fn next(&mut self) -> Duration {
        let seconds = 1 << self.0;
        self.0 = (self.0 + 1).min(2);
        Duration::from_secs(seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_failures_are_bounded_and_media_resets_the_delay() {
        let mut retry = Backoff::default();
        for seconds in [1, 2, 4, 4, 4] {
            assert_eq!(retry.next(), Duration::from_secs(seconds));
        }
        retry.reset();
        assert_eq!(retry.next(), Duration::from_secs(1));
    }

    #[tokio::test]
    async fn retry_is_scoped_to_one_active_wait_and_consumed_once() {
        let a = Switch::default();
        let b = Switch::default();
        let control = a.subscribe();
        let other = b.subscribe();
        let wait = control.delay.wait(Duration::from_secs(4));
        let second = other.delay.wait(Duration::from_secs(4));
        tokio::pin!(wait, second);
        tokio::select! {
            biased;
            _=&mut wait => panic!("first timer ended before retry"),
            _=&mut second => panic!("second timer ended before retry"),
            _=tokio::task::yield_now()=>{}
        }
        let ticket = a.pending().unwrap().0;
        let sibling = b.pending().unwrap().0;
        assert!(!b.retry(ticket) && !a.retry(sibling));
        assert!(a.retry(ticket));
        assert!(a.pending().is_none() && !a.retry(ticket));
        wait.await;
        assert_eq!(b.pending().unwrap().0, sibling);
        b.set(false);
        assert!(!b.retry(sibling));
        second.await;
        b.set(true);
        assert!(b.pending().is_none() && !b.retry(sibling));
    }

    #[tokio::test]
    async fn old_external_feed_and_expired_wait_cannot_wake_the_next_attempt() {
        let switch = Switch::default();
        let original = {
            let first = switch.subscribe();
            let wait = first.delay.wait(Duration::from_secs(4));
            tokio::pin!(wait);
            tokio::select! {
                biased;
                _=&mut wait=>panic!("unexpected wake"),
                _=tokio::task::yield_now()=>{}
            }
            switch.pending().unwrap().0
        };
        assert!(switch.pending().is_none());
        let current = switch.subscribe();
        let next = current.delay.wait(Duration::from_secs(4));
        tokio::pin!(next);
        tokio::select! {
            biased;
            _=&mut next=>panic!("unexpected wake"),
            _=tokio::task::yield_now()=>{}
        }
        assert!(!switch.retry(original));
        let id = switch.pending().unwrap().0;
        switch.delay.0.lock().unwrap().as_mut().unwrap().until = Instant::now();
        assert!(!switch.retry(id) && switch.pending().is_none());
    }
}

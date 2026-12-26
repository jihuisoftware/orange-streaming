//! A decoder has one owner and one latest requested clip-local position.
//! Never hold this lock during native I/O or while sending a decoded block.
use std::sync::{
    Condvar, Mutex,
    atomic::{AtomicU64, Ordering},
};

const STOP: u64 = u64::MAX;

#[derive(Default)]
pub(super) struct Requests {
    epoch: AtomicU64,
    sample: Mutex<u64>,
    changed: Condvar,
}
impl Requests {
    pub fn current(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }
    pub fn select(&self, pos: u64) {
        let mut sample = self.sample.lock().expect("decoder request");
        *sample = pos;
        self.epoch.fetch_add(1, Ordering::Release);
        self.changed.notify_one();
    }
    pub fn stop(&self) {
        let _guard = self.sample.lock().expect("decoder request");
        self.epoch.store(STOP, Ordering::Release);
        self.changed.notify_one();
    }
    #[cfg(any(windows, target_os = "macos", test))]
    pub fn latest(&self) -> Option<(u64, u64)> {
        let sample = self.sample.lock().expect("decoder request");
        let epoch = self.current();
        (epoch != STOP).then_some((epoch, *sample))
    }
    // A failed seek belongs only to the epoch that tried it. Park instead
    // of repeatedly reopening a bad source or terminating a newer seek.
    #[cfg(any(windows, target_os = "macos", test))]
    pub fn wait_for_change(&self, epoch: u64) {
        let guard = self.sample.lock().expect("decoder request");
        let _guard = self
            .changed
            .wait_while(guard, |_| self.current() == epoch)
            .expect("decoder request");
    }
}

#[test]
fn requests_coalesce_and_stop_releases_a_failed_decoder() {
    let requests = std::sync::Arc::new(Requests::default());
    for i in 1..=500 {
        requests.select(i * 1920)
    }
    assert_eq!(requests.latest(), Some((500, 960000)));
    requests.wait_for_change(499);
    let thread = requests.clone();
    let waiter = std::thread::spawn(move || thread.wait_for_change(500));
    requests.stop();
    waiter.join().unwrap();
    assert_eq!(requests.latest(), None);
}

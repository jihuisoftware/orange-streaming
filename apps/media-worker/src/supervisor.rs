use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

// Dedicated to the private supervisor pipe. The normal desktop worker may detach from its parent.
pub type Lease = Arc<Mutex<Instant>>;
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
}
fn deadline(ms: u64) -> Instant {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let remaining = u128::from(ms).saturating_sub(now).min(6000);
    Instant::now() + Duration::from_millis(remaining as u64)
}
pub fn watchdog(ms: u64) -> std::io::Result<Lease> {
    let initial = deadline(ms);
    if initial <= Instant::now() {
        return Err(std::io::Error::other("expired initial playout lease"));
    }
    let deadline = Arc::new(Mutex::new(initial));
    let timer = deadline.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(100));
            if Instant::now() >= *timer.lock().expect("supervisor lease") {
                std::process::exit(75);
            }
        }
    });
    Ok(deadline)
}
pub fn renew(lease: &Lease, renew: Renew) {
    let mut guard = lease.lock().expect("supervisor lease");
    if Instant::now() < *guard {
        *guard = deadline(renew.lease_until_ms);
        drop(guard);
        crate::monitor::supervised_previews(renew.preview_canvases);
    }
}

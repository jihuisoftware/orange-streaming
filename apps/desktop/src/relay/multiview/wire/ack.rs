//! Re-read the exact room before acknowledging. The existing worker
//! commands also check the session, watch revision and incident number.
use super::*;
use orange_program::{
    mix::silence,
    room_monitor::{Alert, Signal},
    video::watch,
};

fn apply(key: &Key, alert: Alert, seen: Instant) -> Result<()> {
    let stale = "提醒已变化，请查看最新状态。";
    if seen.elapsed() >= MAX_AGE || alert.acknowledged {
        return Err(stale);
    }
    let endpoint = Endpoint::existing(key)?;
    let report = endpoint.read(key)?;
    if seen.elapsed() >= MAX_AGE || !report.current_alerts(0).any(|next| alert.matches(next)) {
        return Err(stale);
    }
    let expected = alert.revision;
    let incident = alert.incident;
    let (command, field, edit) = match alert.signal {
        Signal::Silence { bus } => (
            "silence_watch",
            "silence_revision",
            json!(silence::Edit::Acknowledge {
                expected,
                bus,
                incident
            }),
        ),
        Signal::Picture { output, .. } => (
            "picture_watch",
            "picture_revision",
            json!(watch::Edit::Acknowledge {
                expected,
                output,
                incident
            }),
        ),
    };
    let response = request(
        endpoint.address,
        &endpoint.token,
        json!({"command":command,"session_id":key.session,"edit":edit}),
    )
    .map_err(|_| stale)?
    .ok_or(UNAVAILABLE)?;
    if response[field].as_u64() != Some(expected.checked_add(1).ok_or(stale)?) {
        return Err(stale);
    }
    Ok(())
}

pub(in crate::relay::multiview) fn acknowledge(
    key: Key,
    alert: Alert,
    seen: Instant,
    ctx: egui::Context,
) -> mpsc::Receiver<Result<()>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(apply(&key, alert, seen));
        ctx.request_repaint();
    });
    rx
}

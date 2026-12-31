//! A visual cover is latched on the switcher, across cuts and reattachment.
//! Health sampling and protected-source standby always run before this filter.
use super::{Input, OnAir, Prepared, State, Switcher};
use orange_program::scene::{
    MAX_LAYERS,
    capture::curtain::{Edit, Event, Group, Mask, Status},
};
use std::time::{Duration, Instant};
#[cfg(test)]
mod tests;

const CHANGED: &str = "capture cover changed";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    layer: u32,
    group: Group,
    instance: Option<u64>,
    size: Option<(u32, u32)>,
}

#[derive(Default)]
pub(super) struct Bank {
    status: Status,
    signature: [Option<Identity>; MAX_LAYERS],
    release: Option<Edit>,
    last_mask: Mask,
}

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

impl Bank {
    pub(super) fn opening(mask: Mask) -> Self {
        let pending = mask != Mask::default();
        Self {
            status: Status {
                mask,
                pending,
                revision: u64::from(pending),
                ..Default::default()
            },
            ..Default::default()
        }
    }
    pub(super) fn status(&self) -> Status {
        Status {
            now_ms: now_ms(),
            ..self.status
        }
    }
    fn observe(&mut self, current: &Prepared) {
        let mut signature = [None; MAX_LAYERS];
        let mut unavailable = Mask::default();
        for (slot, l) in signature
            .iter_mut()
            .zip(current.scene.layers.iter().filter(|l| l.needs_capture()))
        {
            if let Input::Capture { source, .. } = &l.input {
                let group = Group::of(*source);
                let size = current
                    .sampled
                    .frames
                    .get(&l.id)
                    .map(|image| image.dimensions());
                if size.is_none() || current.sampled.issues.contains_key(&l.id) {
                    unavailable.set(group, true);
                }
                *slot = Some(Identity {
                    layer: l.id,
                    group,
                    instance: current.sampled.instances.get(&l.id).copied(),
                    size,
                });
            }
        }
        if self.signature != signature || self.status.unavailable != unavailable {
            self.signature = signature;
            self.status.unavailable = unavailable;
            self.status.revision += 1;
        }
    }
}

fn eligible(s: &State, edit: Edit, gate: Option<u64>, now: u64) -> bool {
    let Edit::Release {
        group,
        revision,
        version,
        gate: expected,
        seen_ms,
    } = edit
    else {
        return false;
    };
    let status = s.curtain.status;
    gate == Some(expected)
        && s.active.is_some()
        && s.version == version
        && s.pending.is_none()
        && s.applying.is_none()
        && !s.playlist.stopping()
        && revision == status.revision
        && status.mask.blocked(group)
        && !status.unavailable.blocked(group)
        && now
            .checked_sub(seen_ms)
            .is_some_and(|age| age <= Duration::from_secs(3).as_millis() as u64)
}

impl Switcher {
    pub(crate) fn edit_curtain(&self, edit: Edit, gate: Option<u64>) -> Result<(), &'static str> {
        let mut s = self.state.lock().unwrap();
        match edit {
            Edit::Block { group } => {
                // A new block always wins, including against a queued reveal.
                let bank = &mut s.curtain;
                bank.release = None;
                bank.status.mask.set(group, true);
                bank.status.revision += 1;
                bank.status.declined = false;
            }
            Edit::Release { .. } => {
                if s.curtain.status.pending || !eligible(&s, edit, gate, now_ms()) {
                    return Err(CHANGED);
                }
                s.curtain.release = Some(edit);
                s.curtain.status.declined = false;
            }
        }
        s.curtain.status.pending = true;
        Ok(())
    }

    pub(crate) fn curtain_frame(&self, programme: &mut OnAir, gate: Option<u64>) -> u64 {
        let mut s = self.state.lock().unwrap();
        s.curtain.observe(&programme.current);
        if let Some(edit @ Edit::Release { group, .. }) = s.curtain.release.take() {
            if eligible(&s, edit, gate, now_ms()) {
                s.curtain.status.mask.set(group, false);
            } else {
                s.curtain.status.declined = true;
            }
            s.curtain.status.revision += 1;
        }
        let status = s.curtain.status;
        drop(s);
        if status.mask != Mask::default() {
            suppress(&mut programme.current, status.mask);
            if let Some(old) = &mut programme.outgoing {
                suppress(old, status.mask);
            }
        }
        status.revision
    }

    pub(crate) fn curtain_published(&self, ticket: u64, sample: u64) {
        let mut s = self.state.lock().unwrap();
        let bank = &mut s.curtain;
        if bank.status.revision != ticket || !bank.status.pending || bank.release.is_some() {
            return;
        }
        bank.status.sample_48k = Some(sample);
        bank.status.pending = false;
        if bank.last_mask != bank.status.mask {
            bank.last_mask = bank.status.mask;
            let event = Event {
                revision: ticket,
                sample_48k: sample,
                mask: bank.last_mask,
            };
            drop(s);
            if let Some(history) = &self.reporter {
                history.observe(&serde_json::json!({"capture_cover_event":event}));
            }
        }
    }
}

/// Removing only capture entries preserves media, presenter and audio.
/// The delay history drops missing entries before it can sample a past frame.
fn suppress(p: &mut Prepared, mask: Mask) {
    for l in &p.scene.layers {
        if let Input::Capture { source, .. } = &l.input
            && mask.blocked(Group::of(*source))
        {
            p.sampled.frames.remove(&l.id);
        }
    }
}

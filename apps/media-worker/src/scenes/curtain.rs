//! A visual cover is latched on the switcher, across cuts and reattachment.
//! Health sampling and protected-source standby always run before this filter.
use orange_program::canvas::Canvas;
use orange_program::scene::capture::curtain::regions::{Change, Event as MaskEvent, Masks};
use std::sync::Arc;

pub(crate) struct Ticket {
    revision: u64,
    pub(crate) masks: Arc<Masks>,
}
mod hold;
use super::{Input, OnAir, Prepared, State, Switcher};
pub(super) use hold::Pictures;
use orange_program::scene::capture::curtain::hold::Marker;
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
    ready: bool,
    size: Option<(u32, u32)>,
}

#[derive(Default)]
pub(super) struct Bank {
    status: Status,
    signature: [Option<Identity>; MAX_LAYERS],
    release: Option<Edit>,
    holds: Vec<Marker>,
    published_holds: Vec<Marker>,
    pub(super) masks: Arc<Masks>,
    published_masks: Arc<Masks>,
    last_mask: Mask,
}

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

impl Bank {
    pub(super) fn opening(mask: Mask, masks: &Masks) -> Self {
        let pending = mask != Mask::default() || !masks.is_empty();
        Self {
            masks: Arc::new(masks.clone()),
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
                    ready: !l.locked
                        && !current.sampled.issues.contains_key(&l.id)
                        && size.is_some()
                        && current.sampled.instances.contains_key(&l.id),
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
    let status = s.curtain.status;
    let (revision, version, expected, seen_ms, allowed) = match edit {
        Edit::Release {
            group,
            revision,
            version,
            gate,
            seen_ms,
        } => (
            revision,
            version,
            Some(gate),
            seen_ms,
            status.mask.blocked(group) && !status.unavailable.blocked(group),
        ),
        Edit::SetFrozen {
            layer,
            frozen,
            revision,
            version,
            gate,
            seen_ms,
        } => (
            revision,
            version,
            Some(gate),
            seen_ms,
            s.curtain.can_hold(layer, frozen),
        ),
        Edit::OutputMask {
            change,
            version,
            gate,
            revision,
            seen_ms,
        } => (
            revision,
            version,
            gate,
            seen_ms,
            (gate.is_some() || matches!(change, Change::Add { .. }))
                && s.curtain.masks.accepts(change),
        ),
        Edit::Block { .. } => return false,
    };
    gate == expected
        && s.active.is_some()
        && s.version == version
        && s.pending.is_none()
        && s.applying.is_none()
        && !s.playlist.stopping()
        && revision == status.revision
        && allowed
        && now
            .checked_sub(seen_ms)
            .is_some_and(|age| age <= Duration::from_secs(3).as_millis() as u64)
}

impl Switcher {
    pub(crate) fn still_allowed(&self, cover: Option<u64>) -> bool {
        let state = self.state.lock().unwrap();
        let status = &state.curtain.status;
        !status.pending && cover == Some(status.revision)
    }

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
            Edit::OutputMask { change, .. } if !change.supported(&self.canvases) => {
                return Err(CHANGED);
            }
            Edit::Release { .. } | Edit::SetFrozen { .. } | Edit::OutputMask { .. } => {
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

    pub(crate) fn curtain_frame(&self, programme: &mut OnAir, gate: Option<u64>) -> Ticket {
        let mut s = self.state.lock().unwrap();
        s.curtain.observe(&programme.current);
        let mask = s.curtain.status.mask;
        programme.current.check_holds(mask, gate);
        if let Some(old) = &mut programme.outgoing {
            old.check_holds(mask, gate);
        }
        s.curtain.track(&programme.current);
        if let Some(edit) = s.curtain.release.take() {
            if eligible(&s, edit, gate, now_ms()) {
                match edit {
                    Edit::Release { group, .. } => s.curtain.status.mask.set(group, false),
                    Edit::SetFrozen {
                        layer,
                        frozen,
                        gate,
                        ..
                    } => {
                        programme
                            .current
                            .held
                            .set(layer, frozen, gate, &programme.current.sampled);
                        s.curtain.track(&programme.current);
                    }
                    Edit::OutputMask { change, .. } => {
                        if !Arc::make_mut(&mut s.curtain.masks).apply(change) {
                            s.curtain.status.declined = true;
                        }
                    }
                    Edit::Block { .. } => unreachable!(),
                }
            } else {
                s.curtain.status.declined = true;
            }
            s.curtain.status.revision += 1;
        }
        let status = s.curtain.status;
        let masks = Arc::clone(&s.curtain.masks);
        drop(s);
        if status.mask != Mask::default() {
            suppress(&mut programme.current, status.mask);
            if let Some(old) = &mut programme.outgoing {
                suppress(old, status.mask);
            }
        }
        Ticket {
            revision: status.revision,
            masks,
        }
    }

    pub(crate) fn curtain_published(&self, frame: Ticket, sample: u64) {
        let ticket = frame.revision;
        let mut s = self.state.lock().unwrap();
        let bank = &mut s.curtain;
        if bank.status.revision != ticket || !bank.status.pending || bank.release.is_some() {
            return;
        }
        bank.status.sample_48k = Some(sample);
        bank.status.pending = false;
        let cover = (bank.last_mask != bank.status.mask).then(|| {
            bank.last_mask = bank.status.mask;
            Event {
                revision: ticket,
                sample_48k: sample,
                mask: bank.last_mask,
            }
        });
        let held = (bank.published_holds != bank.holds).then(|| {
            bank.published_holds.clone_from(&bank.holds);
            orange_program::scene::capture::curtain::hold::Event {
                revision: ticket,
                sample_48k: sample,
                layers: bank.holds.clone(),
            }
        });
        let areas = (bank.published_masks != frame.masks).then(|| {
            bank.published_masks = frame.masks;
            MaskEvent {
                revision: ticket,
                sample_48k: sample,
                landscape: bank.published_masks.rows(Canvas::Landscape).len(),
                portrait: bank.published_masks.rows(Canvas::Portrait).len(),
            }
        });
        drop(s);
        if let Some(history) = &self.reporter {
            if let Some(event) = cover {
                history.observe(&serde_json::json!({"capture_cover_event":event}));
            }
            if let Some(event) = areas {
                history.observe(&serde_json::json!({"output_mask_event":event}));
            }
            if let Some(event) = held {
                history.observe(&serde_json::json!({"capture_hold_event":event}));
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

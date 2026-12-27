//! Latch a request at a programme frame boundary, acknowledge after all canvases.
use crate::{monitor, scenes::OnAir};
use orange_program::scene::capture::Loss;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::{
    sync::{Mutex, MutexGuard},
    time::Instant,
};

pub enum Replacement {
    Builtin,
    Scene(Box<OnAir>),
}

/// The blocking preparation task retains this permit even after a client
/// timeout, preventing a backlog of decoders while the current cover plays.
pub struct Loading {
    busy: Arc<AtomicBool>,
    revision: u64,
}
impl Drop for Loading {
    fn drop(&mut self) {
        self.busy.store(false, Ordering::Release);
    }
}

#[derive(Clone, Copy)]
pub struct MediaReturn {
    pub id: i64,
    pub edit: orange_program::team::media_fade::Edit,
    pub expires: u64,
}

#[derive(Default)]
pub struct Standby(Mutex<State>);
#[derive(Default)]
pub struct State {
    team: Option<bool>,
    local_backup: Option<String>,
    loading: Arc<AtomicBool>,
    replacement: Option<Replacement>,
    replacing: bool,
    backup_missing: bool,
    last_missing: bool,
    receipt: Option<i64>,
    returning: Option<MediaReturn>,
    revision: u64,
    active: bool,
    requested: Option<Instant>,
    applied: Option<(u64, u64)>,
    fallback: bool,
    blocked_by: Option<Loss>,
    trigger: Option<Loss>,
}
#[derive(Clone, Copy)]
pub struct Frame {
    revision: u64,
    pub active: bool,
}
impl Frame {
    pub fn revision(self) -> u64 {
        self.revision
    }
}
impl State {
    pub fn revision(&self) -> u64 {
        self.revision
    }
}
impl Standby {
    pub fn reserve_backup(&self, expected: u64) -> Result<Loading, &'static str> {
        let s = self.0.lock().unwrap();
        if s.team.is_some() || !s.active || s.revision != expected {
            return Err("standby changed");
        }
        if s.requested.is_some() || s.loading.swap(true, Ordering::AcqRel) {
            return Err("standby pending");
        }
        Ok(Loading {
            busy: Arc::clone(&s.loading),
            revision: expected,
        })
    }
    pub fn replace_backup(
        &self,
        prepared: Replacement,
        permit: Loading,
    ) -> Result<u64, &'static str> {
        let mut s = self.0.lock().unwrap();
        if !Arc::ptr_eq(&s.loading, &permit.busy)
            || !s.active
            || s.revision != permit.revision
            || s.requested.is_some()
        {
            return Err("standby changed");
        }
        s.revision = s.revision.checked_add(1).ok_or("standby changed")?;
        s.replacement = Some(prepared);
        s.replacing = true;
        s.requested = Some(Instant::now());
        s.applied = None;
        Ok(s.revision)
    }
    pub fn take_backup(&self, frame: Frame) -> Option<Replacement> {
        let mut s = self.0.lock().unwrap();
        if !frame.active || s.revision != frame.revision {
            return None;
        }
        let next = s.replacement.take()?;
        s.local_backup = match &next {
            Replacement::Builtin => None,
            Replacement::Scene(air) => Some(air.current.scene.name.clone()),
        };
        s.backup_missing = false;
        Some(next)
    }
    pub fn local_backup(&self, name: String) {
        self.0.lock().unwrap().local_backup = Some(name);
    }
    pub fn backup_missing(&self, missing: bool) {
        self.0.lock().unwrap().backup_missing = missing;
    }
    pub fn begin_team(&self, active: bool, custom_backup: bool) {
        let mut s = self.0.lock().unwrap();
        s.team = Some(custom_backup);
        s.active = active;
        s.requested = Some(Instant::now());
    }
    pub fn team_control(&self) -> Option<orange_program::team::SceneControl> {
        let s = self.0.lock().unwrap();
        Some(orange_program::team::SceneControl {
            revision: s.revision,
            backup: s.active,
            custom_backup: s.team?,
            blocked_by: s.blocked_by,
            pending: s.requested.is_some(),
            sample_48k: s.applied.map(|a| a.0),
            elapsed_ms: s.applied.map(|a| a.1),
            receipt: if s.applied.is_some() { s.receipt } else { None },
        })
    }
    pub fn team_change(
        &self,
        expected: u64,
        active: bool,
        receipt: i64,
        apply: impl FnOnce() -> bool,
    ) -> bool {
        self.team_switch(expected, active, receipt, None, apply)
    }
    pub fn team_return(&self, request: MediaReturn, ready: impl FnOnce() -> bool) -> bool {
        request.edit.valid_return()
            && self.team_switch(
                request.edit.scene_revision,
                false,
                request.id,
                Some(request),
                ready,
            )
    }
    fn team_switch(
        &self,
        expected: u64,
        active: bool,
        receipt: i64,
        returning: Option<MediaReturn>,
        apply: impl FnOnce() -> bool,
    ) -> bool {
        let mut s = self.0.lock().unwrap();
        if s.team.is_none()
            || receipt <= 0
            || s.requested.is_some()
            || expected != s.revision
            || (!active && s.blocked_by.is_some())
            || active == s.active
        {
            return false;
        }
        let Some(next) = s.revision.checked_add(1) else {
            return false;
        };
        if !apply() {
            return false;
        }
        s.revision = next;
        s.active = active;
        s.receipt = Some(receipt);
        s.returning = returning;
        s.requested = Some(Instant::now());
        s.applied = None;
        true
    }

    pub fn change(
        &self,
        expected: u64,
        active: bool,
        check: impl FnOnce() -> Result<(), &'static str>,
    ) -> Result<u64, &'static str> {
        let mut s = self.0.lock().unwrap();
        if s.active == active
            && (expected == s.revision || expected.checked_add(1) == Some(s.revision))
        {
            return Ok(s.revision);
        }
        if expected != s.revision {
            return Err("standby changed");
        }
        // An emergency may supersede a return, never the other way around.
        if !active && s.requested.is_some() {
            return Err("standby pending");
        }
        if !active && s.blocked_by.is_some() {
            return Err("protected source missing");
        }
        let next = s.revision.checked_add(1).ok_or("standby changed")?;

        check()?;
        s.revision = next;
        s.active = active;
        s.trigger = None;
        s.requested = Some(Instant::now());
        s.applied = None;
        Ok(next)
    }
    #[cfg(test)]
    fn capture_frame(&self, prior: Frame, loss: Option<Loss>, suspend: impl FnOnce()) -> Frame {
        self.prepare_frame(prior, loss, suspend, |_| panic!("unexpected media return"))
            .0
    }
    /// Evaluate the snapshot that will be painted. Return the rejected
    /// request ID to the caller so reporting never blocks the scene lock.
    pub fn prepare_frame(
        &self,
        prior: Frame,
        loss: Option<Loss>,
        suspend: impl FnOnce(),
        start: impl FnOnce(MediaReturn) -> bool,
    ) -> (Frame, Option<i64>) {
        let mut s = self.0.lock().unwrap();
        s.blocked_by = loss;
        // A return that arrived during sampling belongs to the next frame.
        // Never consume its audio while this snapshot is still covered.
        if prior.active && !s.active && loss.is_none() {
            return (prior, None);
        }
        let mut rejected = None;
        if let Some(request) = s.returning.take()
            && (loss.is_some() || !start(request))
        {
            rejected = Some(request.id);
        }
        if (rejected.is_some() || loss.is_some()) && !s.active {
            s.revision = s.revision.saturating_add(1);
            s.requested = Some(Instant::now());
            s.active = true;
            s.applied = None;
            s.trigger = loss;
            // An automatic cover must never acknowledge an older return.
            s.receipt = None;
            suspend();
        }
        (
            Frame {
                revision: s.revision,
                active: s.active,
            },
            rejected,
        )
    }
    pub fn frame(&self) -> Frame {
        let s = self.0.lock().unwrap();
        Frame {
            revision: s.revision,
            active: s.active,
        }
    }
    pub fn stage<T>(
        &self,
        frame: Frame,
        enqueue: impl FnOnce() -> Result<T, &'static str>,
    ) -> Result<T, &'static str> {
        let s = self.0.lock().unwrap();
        if s.revision != frame.revision || (!s.active && s.requested.is_some()) {
            return Err("standby changed");
        }
        enqueue()
    }
    pub fn programme_permit(
        &self,
        expected: Option<u64>,
    ) -> Result<MutexGuard<'_, State>, &'static str> {
        let guard = self.permit()?;
        if guard.team.map(|_| guard.revision) != expected {
            return Err("scene changed");
        }
        Ok(guard)
    }
    pub fn permit(&self) -> Result<MutexGuard<'_, State>, &'static str> {
        let s = self.0.lock().unwrap();
        if s.active || s.requested.is_some() || s.fallback {
            return Err("on standby");
        }
        Ok(s)
    }
    pub fn encoded(&self, frame: Frame, sample: u64, fallback: bool) {
        if let Some(event) = self.acknowledge(frame, sample, fallback) {
            monitor::report(event);
        }
    }
    fn acknowledge(&self, frame: Frame, sample: u64, fallback: bool) -> Option<Value> {
        let mut s = self.0.lock().unwrap();
        if s.revision != frame.revision || s.replacement.is_some() {
            return None;
        }
        let missing = (s.active || fallback) && s.backup_missing;
        let changed = s.fallback != fallback || s.last_missing != missing;
        s.last_missing = missing;
        s.fallback = fallback;
        let request = s.requested.take();
        if !changed && request.is_none() {
            return None;
        }
        let ms = request.map_or(0, |r| r.elapsed().as_millis() as u64);
        s.applied = Some((sample, ms));
        let replaced = std::mem::take(&mut s.replacing);
        let event = json!({"standby_event":{"replaced":replaced,"custom_backup":s.local_backup.is_some(),"backup_missing":missing,"trigger":s.trigger,"revision":s.revision,"active":s.active,"fallback":fallback,"sample_48k":sample,"elapsed_ms":ms}});
        Some(event)
    }
    pub fn snapshot(&self) -> Value {
        let s = self.0.lock().unwrap();
        json!({"replace_supported":true,"loading_backup":s.loading.load(Ordering::Acquire),
            "custom_backup":s.local_backup.is_some(),"local_backup":s.local_backup,"backup_missing":s.backup_missing,
            "trigger":s.trigger,"blocked_by":s.blocked_by,"active":s.active,"fallback":s.fallback,"revision":s.revision,"pending":s.requested.is_some(),
            "sample_48k":s.applied.map(|a|a.0),"elapsed_ms":s.applied.map(|a|a.1)})
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backup_load_is_bounded_and_expired_preparations_cannot_replace_a_new_cover() {
        let gate = Standby::default();
        assert!(gate.reserve_backup(0).is_err());
        gate.change(0, true, || Ok(())).unwrap();
        assert!(gate.reserve_backup(1).is_err());
        gate.acknowledge(gate.frame(), 0, false).unwrap();
        let permit = gate.reserve_backup(1).unwrap();
        assert!(gate.reserve_backup(1).is_err());
        assert_eq!(gate.snapshot()["loading_backup"], true);
        gate.change(1, false, || Ok(())).unwrap();
        gate.change(2, true, || Ok(())).unwrap();
        gate.acknowledge(gate.frame(), 1920, false).unwrap();
        assert_eq!(
            gate.replace_backup(Replacement::Builtin, permit),
            Err("standby changed")
        );
        assert_eq!(gate.snapshot()["revision"], 3);
        let permit = gate.reserve_backup(3).unwrap();
        drop(permit);
        assert_eq!(gate.snapshot()["loading_backup"], false);
    }

    #[test]
    fn replacement_while_a_capture_is_missing_keeps_protection_and_waits_for_output() {
        let gate = Standby::default();
        gate.local_backup("private".into());
        let loss = Loss {
            scene: 3,
            layer: 9,
            source: orange_program::scene::capture::Kind::Window,
        };
        let first = gate.capture_frame(gate.frame(), Some(loss), || {});
        gate.acknowledge(first, 0, false).unwrap();
        let permit = gate.reserve_backup(1).unwrap();
        assert_eq!(gate.replace_backup(Replacement::Builtin, permit), Ok(2));
        assert!(gate.take_backup(first).is_none());
        let next = gate.frame();
        assert!(gate.acknowledge(next, 1920, false).is_none());
        assert_eq!(gate.change(2, false, || panic!()), Err("standby pending"));
        assert!(matches!(gate.take_backup(next), Some(Replacement::Builtin)));
        assert_ne!(gate.snapshot()["pending"], false);
        let e = gate.acknowledge(next, 3840, false).unwrap();
        assert_eq!(e["standby_event"]["replaced"], true);
        assert_eq!(e["standby_event"]["custom_backup"], false);
        assert_eq!(gate.snapshot()["blocked_by"], json!(loss));
        assert_eq!(gate.change(1, false, || panic!()), Err("standby changed"));
        assert_eq!(
            gate.change(2, false, || panic!()),
            Err("protected source missing")
        );
        gate.capture_frame(next, None, || panic!());
        assert_eq!(gate.change(2, false, || Ok(())), Ok(3));
    }

    #[test]
    fn backup_decoder_loss_does_not_release_or_leak_a_scene_name() {
        let gate = Standby::default();
        gate.local_backup("私有标题".into());
        gate.change(0, true, || Ok(())).unwrap();
        let frame = gate.frame();
        let event = gate.acknowledge(frame, 0, false).unwrap();
        assert_eq!(event["standby_event"]["custom_backup"], true);
        assert!(!event.to_string().contains("私有标题"));
        gate.backup_missing(true);
        let event = gate.acknowledge(frame, 1920, false).unwrap();
        assert_eq!(event["standby_event"]["backup_missing"], true);
        assert_eq!(gate.snapshot()["active"], true);
        assert!(gate.acknowledge(frame, 3840, false).is_none());
        gate.backup_missing(false);
        assert!(gate.acknowledge(frame, 5760, false).is_some());
        assert!(gate.frame().active);
    }
    #[test]
    fn team_commands_are_confirmed_only_for_the_matching_encoded_block() {
        let gate = Standby::default();
        assert!(gate.programme_permit(None).is_ok());
        assert!(gate.programme_permit(Some(0)).is_err());
        assert!(!gate.team_change(0, true, 1, || panic!()));
        gate.begin_team(true, true);
        assert!(gate.team_control().unwrap().pending);
        let first = gate.frame();
        assert!(first.active);
        gate.acknowledge(first, 0, false).unwrap();
        assert!(gate.programme_permit(Some(0)).is_err());
        assert!(!gate.team_change(0, false, 1, || false));
        assert!(gate.team_change(0, false, 2, || true));
        assert!(gate.programme_permit(Some(1)).is_err());
        assert!(!gate.team_change(1, true, 3, || panic!()));
        assert!(gate.acknowledge(first, 1920, false).is_none());
        assert!(gate.team_control().unwrap().receipt.is_none());
        gate.acknowledge(gate.frame(), 3840, false).unwrap();
        let status = gate.team_control().unwrap();
        assert_eq!(
            (status.revision, status.receipt, status.sample_48k),
            (1, Some(2), Some(3840))
        );
        assert!(gate.programme_permit(Some(0)).is_err());
        assert!(gate.programme_permit(None).is_err());
        assert!(gate.programme_permit(Some(1)).is_ok());
        assert!(!gate.team_change(0, true, 4, || panic!()));
        assert!(gate.team_change(1, true, 5, || true));
        assert!(gate.permit().is_err());
    }
    #[test]
    fn team_media_return_waits_for_matching_picture_and_fails_closed() {
        use orange_program::team::media_fade::Edit;
        for (loss, ready) in [(false, true), (true, true), (false, false)] {
            let gate = Standby::default();
            gate.begin_team(true, true);
            let old = gate.frame();
            gate.acknowledge(old, 0, false).unwrap();
            let request = MediaReturn {
                id: 17,
                edit: Edit {
                    scene_revision: 0,
                    revision: 0,
                    target: 25,
                    fade_ms: 1000,
                },
                expires: 9,
            };
            assert!(gate.team_return(request, || true));
            assert!(!gate.team_return(request, || panic!()));
            let (held, rejection) = gate.prepare_frame(old, None, || panic!(), |_| panic!());
            assert!(held.active && rejection.is_none());
            assert!(gate.acknowledge(held, 1920, false).is_none());
            let mut applied = false;
            let missing = loss.then_some(Loss {
                scene: 1,
                layer: 2,
                source: orange_program::scene::capture::Kind::Window,
            });
            let (next, rejection) = gate.prepare_frame(
                gate.frame(),
                missing,
                || {},
                |r| {
                    assert_eq!((r.id, r.expires, r.edit), (17, 9, request.edit));
                    applied = true;
                    ready
                },
            );
            assert_eq!(applied, !loss);
            assert_eq!(next.active, loss || !ready);
            assert_eq!(rejection, next.active.then_some(17));
            assert!(gate.team_control().unwrap().receipt.is_none());
            gate.acknowledge(next, 3840, false).unwrap();
            assert_eq!(
                gate.team_control().unwrap().receipt,
                (!next.active).then_some(17)
            );
            assert_eq!(
                gate.capture_frame(next, None, || panic!()).active,
                next.active
            );
        }
    }

    #[test]
    fn team_loss_retires_return_receipt_and_blocks_even_an_authenticated_restore() {
        let gate = Standby::default();
        let missing = Some(Loss {
            scene: 1,
            layer: 2,
            source: orange_program::scene::capture::Kind::Window,
        });
        gate.begin_team(true, true);
        let start = gate.capture_frame(gate.frame(), missing, || panic!());
        gate.acknowledge(start, 0, false).unwrap();
        assert!(!gate.team_change(0, false, 1, || panic!()));
        assert!(gate.capture_frame(start, None, || panic!()).active);
        assert!(gate.team_change(0, false, 2, || true));
        let old = gate.frame();
        let covered = gate.capture_frame(old, missing, || {});
        assert!(covered.active);
        assert!(gate.acknowledge(old, 1920, false).is_none());
        gate.acknowledge(covered, 3840, false).unwrap();
        let control = gate.team_control().unwrap();
        assert_eq!(control.receipt, None);
        assert_eq!(control.blocked_by, missing);
        assert_eq!(control.revision, 2);
        assert!(!gate.team_change(2, false, 3, || panic!()));
        assert!(gate.capture_frame(covered, None, || panic!()).active);
        assert!(gate.team_change(2, false, 4, || true));
    }
    #[test]
    fn protected_source_intercepts_return_and_waits_for_operator() {
        let gate = Standby::default();
        let lost = Some(Loss {
            scene: 2,
            layer: 4,
            source: orange_program::scene::capture::Kind::Camera,
        });
        let first = gate.capture_frame(gate.frame(), lost, || {});
        assert!(first.active);
        let event = gate.acknowledge(first, 1600, false).unwrap();
        assert_eq!(event["standby_event"]["trigger"]["layer"], 4);
        let held = gate.capture_frame(first, lost, || panic!());
        assert_eq!(held.revision, 1);
        assert_eq!(
            gate.change(1, false, || panic!()),
            Err("protected source missing")
        );
        assert!(gate.capture_frame(held, None, || panic!()).active);
        assert!(gate.snapshot()["blocked_by"].is_null());
        assert_eq!(gate.change(1, false, || Ok(())), Ok(2));
        let stale = gate.frame();
        let next = gate.capture_frame(stale, lost, || {});
        assert!(next.active);
        assert_eq!(next.revision, 3);
        assert!(gate.acknowledge(stale, 3200, false).is_none());
        gate.acknowledge(next, 3200, false).unwrap();
        gate.capture_frame(next, None, || panic!());
        assert!(gate.change(1, false, || panic!()).is_err());
        assert_eq!(gate.change(3, false, || Ok(())), Ok(4));
        assert!(gate.capture_frame(next, None, || panic!()).active);
        let resumed = gate.capture_frame(gate.frame(), None, || panic!());
        assert!(!resumed.active);
        gate.acknowledge(resumed, 4800, false).unwrap();
        assert!(gate.permit().is_ok());
    }
    #[test]
    fn only_matching_encoded_frames_confirm_switches() {
        let gate = Standby::default();
        let live = gate.frame();
        assert_eq!(gate.change(0, true, || Ok(())), Ok(1));
        assert_eq!(gate.change(0, true, || panic!()), Ok(1));
        gate.acknowledge(live, 0, false);
        assert_eq!(gate.snapshot()["pending"], true);
        assert!(gate.permit().is_err());
        assert!(gate.change(1, false, || panic!()).is_err());
        assert!(gate.stage::<()>(live, || panic!()).is_err());
        gate.acknowledge(gate.frame(), 1600, false);
        assert!(gate.change(1, false, || Err("scene changed")).is_err());
        assert!(gate.frame().active);
        assert_eq!(gate.change(1, false, || Ok(())), Ok(2));
        let stale = gate.frame();
        assert_eq!(gate.change(2, true, || Ok(())), Ok(3));
        gate.acknowledge(stale, 3200, false);
        assert!(gate.permit().is_err());
        gate.acknowledge(gate.frame(), 4800, false);
        assert_eq!(gate.snapshot()["sample_48k"], 4800);
        assert!(gate.change(1, false, || panic!()).is_err());
    }
}

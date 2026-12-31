//! A single off-air asset cache for a local scene desk. It owns no device
//! subscriptions and never advances the media clock. Only an explicit take
//! matching the exact scene, bindings and live revisions can consume it.
use super::{Prepared, Scene, Stage, Switcher, Transition, Value, json};
use orange_program::scene::automation::Request;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const EXPIRED: &str = "preload changed";
const LIFETIME: Duration = Duration::from_secs(60);
pub(super) struct Slot {
    id: Arc<str>,
    expected: u64,
    gate: u64,
    deadline: Instant,
    ready: Option<Box<Prepared>>,
    activating: bool,
}
impl Slot {
    pub(super) fn status(&self) -> Value {
        json!({"id":self.id.as_ref(),"expected":self.expected,"gate":self.gate,
            "clock_take":true,"automatic_mix":true,"activating":self.activating,"ready":self.ready.is_some(),"remaining_ms":self.deadline.saturating_duration_since(Instant::now()).as_millis()})
    }
    fn valid(&self, gate: u64) -> bool {
        gate == self.gate && Instant::now() < self.deadline
    }
}

/// Keep the reservation in the control future, never the blocking decoder.
/// Timeouts and dropped requests cannot install a late result.
pub(crate) struct Loading<'a> {
    switcher: &'a Switcher,
    id: Arc<str>,
    done: bool,
}
impl Drop for Loading<'_> {
    fn drop(&mut self) {
        if !self.done {
            let mut s = self.switcher.state.lock().unwrap();
            if s.preload
                .as_ref()
                .is_some_and(|slot| Arc::ptr_eq(&slot.id, &self.id))
            {
                s.preload = None;
            }
        }
    }
}
impl Loading<'_> {
    pub fn schedule(
        mut self,
        request: Request,
        prepared: Box<Prepared>,
    ) -> Result<u64, &'static str> {
        let mut s = self.switcher.state.lock().unwrap();
        if !s.preload.as_ref().is_some_and(|slot| {
            Arc::ptr_eq(&slot.id, &self.id) && slot.valid(request.gate) && slot.ready.is_none()
        }) {
            return Err(EXPIRED);
        }
        let rev = self
            .switcher
            .arm_locked(&mut s, request, self.id.clone(), prepared)?;
        s.preload = None;
        self.done = true;
        Ok(rev)
    }

    pub fn install(mut self, prepared: Box<Prepared>) -> Result<(), &'static str> {
        let mut s = self.switcher.state.lock().unwrap();
        let slot = s
            .preload
            .as_mut()
            .filter(|slot| Arc::ptr_eq(&slot.id, &self.id) && Instant::now() < slot.deadline)
            .ok_or(EXPIRED)?;
        slot.deadline = Instant::now() + LIFETIME;
        slot.ready = Some(prepared);
        self.done = true;
        Ok(())
    }
}
impl Switcher {
    pub fn reserve_preload(
        &self,
        id: String,
        expected: u64,
        gate: u64,
    ) -> Result<Loading<'_>, &'static str> {
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid preload");
        }
        let mut s = self.state.lock().unwrap();
        if s.active.is_none()
            || s.version != expected
            || s.applying.is_some()
            || s.pending.is_some()
            || s.automation.active()
            || s.playlist.busy()
            || s.preload.is_some()
        {
            return Err("scene change pending");
        }
        let id = Arc::<str>::from(id);
        s.preload = Some(Slot {
            id: id.clone(),
            expected,
            gate,
            ready: None,
            activating: false,
            deadline: Instant::now() + Duration::from_secs(20),
        });
        Ok(Loading {
            switcher: self,
            id,
            done: false,
        })
    }
    pub fn load_assets(&self, scene: Scene) -> Result<Box<Prepared>, &'static str> {
        let _exclusive = self
            .preparing
            .try_lock()
            .map_err(|_| "scene change pending")?;
        Prepared::load(scene, Some(self), &self.profile, false).map(Box::new)
    }
    fn discard_if(&self, check: impl FnOnce(&Slot) -> bool) {
        let discard = {
            let mut s = self.state.lock().unwrap();
            if !s.preload.as_ref().is_some_and(check) {
                return;
            }
            s.preload.take()
        };
        drop(discard);
    }
    pub fn expire_preload(&self, gate: u64) {
        self.discard_if(|slot| slot.gate < gate || Instant::now() >= slot.deadline);
    }
    pub fn release_preload(&self, id: Option<&str>) {
        self.discard_if(|slot| id.is_none_or(|id| slot.id.as_ref() == id));
        if let Some(id) = id {
            self.release_armed(id);
        }
    }

    #[cfg(test)]
    pub fn consume_preload(
        &self,
        id: &str,
        expected: u64,
        gate: u64,
        scene: Scene,
        transition: Transition,
    ) -> Result<Stage, &'static str> {
        self.consume_for_take(id, expected, gate, scene, transition, None)
    }

    pub fn consume_for_take(
        &self,
        id: &str,
        expected: u64,
        gate: u64,
        scene: Scene,
        transition: Transition,
        mix_recall: Option<super::MixRecall>,
    ) -> Result<Stage, &'static str> {
        transition.validate()?;
        let _exclusive = self
            .preparing
            .try_lock()
            .map_err(|_| "scene change pending")?;
        let mut prepared = {
            let mut s = self.state.lock().unwrap();
            if let Some(version) = Self::check(&s, expected, &scene, transition, mix_recall)? {
                return Ok(Stage::AlreadyAccepted(version));
            }
            if !s.preload.as_ref().is_some_and(|slot| {
                slot.id.as_ref() == id
                    && slot.valid(gate)
                    && slot.expected == expected
                    && slot.ready.as_ref().is_some_and(|p| p.scene == scene)
            }) {
                return Err(EXPIRED);
            }
            s.preload.take().unwrap().ready.unwrap()
        };
        prepared.transition = transition;
        prepared.mix_recall = mix_recall;
        self.activate(prepared).map(Stage::Ready)
    }
    // Move the cached assets out while opening the explicitly authorised
    // inputs. Keep the ticket in the slot until installation, so a cancelled
    // request, timeout or background handoff can invalidate late work.
    pub fn reserve_auto(
        &self,
        id: &str,
        spec: Request,
        scene: &Scene,
    ) -> Result<(Loading<'_>, Box<Prepared>), &'static str> {
        let mut s = self.state.lock().unwrap();
        let _ = s.can_arm(spec)?;
        let slot = s
            .preload
            .as_mut()
            .filter(|p| {
                p.id.as_ref() == id
                    && p.valid(spec.gate)
                    && p.expected == spec.expected
                    && p.ready.as_ref().is_some_and(|v| v.scene == *scene)
            })
            .ok_or(EXPIRED)?;
        let prepared = slot.ready.take().unwrap();
        slot.activating = true;
        Ok((
            Loading {
                switcher: self,
                id: slot.id.clone(),
                done: false,
            },
            prepared,
        ))
    }
    pub fn activate(&self, prepared: Box<Prepared>) -> Result<Box<Prepared>, &'static str> {
        self.activate_while(prepared, || true)
    }
    pub(super) fn activate_while(
        &self,
        mut prepared: Box<Prepared>,
        valid: impl Fn() -> bool,
    ) -> Result<Box<Prepared>, &'static str> {
        if !valid() {
            return Err(EXPIRED);
        }
        prepared
            .inputs
            .sync_in(prepared.scene.bindings(), self.scope.as_ref());
        prepared
            .inputs
            .wait_ready_while(Duration::from_secs(5), &valid)?;
        prepared.inputs.check_sizes(&prepared.scene)?;
        if let Some(feed) = &prepared.host {
            // A dormant renderer has an old neutral pose. Refresh just that
            // renderer, without changing the pose of an on-air presenter.
            if Arc::strong_count(feed) == 1 && feed.latest().is_err() {
                feed.request(orange_avatar::layer::pose(0, 0));
            }
            let deadline = Instant::now() + Duration::from_secs(1);
            while feed.latest().is_err() {
                if !valid() {
                    return Err(EXPIRED);
                }
                if Instant::now() >= deadline {
                    return Err("preloaded host unavailable");
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        Ok(prepared)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::scene::{
        Input,
        capture::{Kind, Target},
    };

    fn active() -> Switcher {
        let s = Switcher::default();
        s.published(&Scene::new(1, "live".into()), 1920);
        s
    }
    #[test]
    fn late_loads_cannot_replace_newer_reservations_or_cross_the_cover() {
        let s = active();
        let key = "a".repeat(32);
        let b = Scene::new(2, "B".into());
        let cancelled = s.reserve_preload(key.clone(), 0, 1).unwrap();
        assert!(s.reserve_preload("b".repeat(32), 0, 1).is_err());
        s.release_preload(Some(&key));
        let replacement = s.reserve_preload(key.clone(), 0, 1).unwrap();
        assert!(
            cancelled
                .install(s.load_assets(b.clone()).unwrap())
                .is_err()
        );
        replacement
            .install(s.load_assets(b.clone()).unwrap())
            .unwrap();
        assert_eq!(s.status()["preload"]["ready"], true);
        assert!(
            s.consume_preload(&key, 0, 2, b.clone(), Transition::default())
                .is_err()
        );
        s.expire_preload(2);
        assert!(s.status()["preload"].is_null());
        let dropped = s.reserve_preload(key.clone(), 0, 2).unwrap();
        drop(dropped);
        assert!(s.status()["preload"].is_null());
        let timed = s.reserve_preload(key.clone(), 0, 2).unwrap();
        timed.install(s.load_assets(b.clone()).unwrap()).unwrap();
        s.state.lock().unwrap().preload.as_mut().unwrap().deadline = Instant::now();
        assert!(
            s.consume_preload(&key, 0, 2, b, Transition::default())
                .is_err()
        );
        s.expire_preload(2);
        assert!(s.status()["preload"].is_null());
        assert!(s.begin_frame(3840).is_none());
        assert_eq!(s.status()["id"], 1);
    }

    #[test]
    fn cached_scene_is_exact_single_use_and_independent_of_the_live_clock() {
        let s = active();
        let b = Scene::new(2, "B".into());
        let key = "a".repeat(32);
        let cut = Transition::default();
        let ticket = s.reserve_preload(key.clone(), 0, 0).unwrap();
        ticket.install(s.load_assets(b.clone()).unwrap()).unwrap();
        s.release_preload(Some(&"b".repeat(32)));
        let mut changed = b.clone();
        changed.background = [11, 22, 33];
        assert!(s.consume_preload(&key, 0, 0, changed, cut).is_err());
        assert!(
            s.consume_preload(&"d".repeat(32), 0, 0, b.clone(), cut)
                .is_err()
        );
        assert!(s.begin_frame(5760).is_none());
        let staged = s.consume_preload(&key, 0, 0, b.clone(), cut).unwrap();
        assert!(s.status()["preload"].is_null());
        assert_eq!(s.enqueue(0, staged), Ok(1));
        assert!(matches!(
            s.consume_preload(&key, 0, 0, b.clone(), cut),
            Ok(Stage::AlreadyAccepted(1))
        ));
        let applied = s.begin_frame(7680).unwrap();
        assert_eq!(s.published(&applied.scene, 7680), Some(1));
        assert_eq!(s.status()["sample_48k"], 7680);
        assert!(s.consume_preload(&key, 1, 0, b, cut).is_err());
        assert!(s.begin_frame(9600).is_none());
    }

    #[test]
    fn no_capture_is_opened_until_take_and_rebinding_invalidates_the_slot() {
        let s = active();
        let mut b = Scene::new(2, "B".into());
        let source = |process| Input::Capture {
            source: Kind::Window,
            stretch: false,
            standby_on_loss: false,
            target: Some(Target::Window {
                handle: 12,
                process,
                thread: 123,
                class: "fixture".into(),
            }),
        };
        b.add(source(2)).unwrap();
        let key = "a".repeat(32);
        let ticket = s.reserve_preload(key.clone(), 0, 3).unwrap();
        let loaded = s.load_assets(b.clone()).unwrap();
        assert!(loaded.inputs.sample().issues.is_empty());
        ticket.install(loaded).unwrap();
        b.layers.last_mut().unwrap().input = source(3);
        assert!(
            s.consume_preload(&key, 0, 3, b, Transition::default())
                .is_err()
        );
        assert!(s.status()["preload"]["ready"] == true);
        assert!(!s.status().to_string().contains("fixture"));
        s.release_preload(None);
    }
}

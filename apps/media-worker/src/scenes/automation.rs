//! Keep the approved copy separate from manual takes. It can wait for a
//! transport indefinitely without ever advancing the incoming media.
use super::{Prepared, State, Switcher, Value, json};
use orange_program::scene::automation::{
    DelayAction, DelayChange, EXTEND_SECONDS, Event, MAX_DELAY_SAMPLES, Phase, Request, Trigger,
};
use std::sync::Arc;
pub(super) mod clock;
#[cfg(test)]
mod mix_tests;

const CHANGED: &str = "automatic take changed";

pub(super) struct Plan {
    slot: Arc<str>,
    gate: u64,
    prepared: Box<Prepared>,
    due: Option<u64>,
    wall: Option<clock::Deadline>,
    immediate: bool,
    last_pose: Option<u64>,
}

#[derive(Default)]
pub(super) struct Automation {
    pub(super) clock: u64,
    plan: Option<Plan>,
    last: Option<Event>,
}
impl Automation {
    pub(super) fn visual_link(
        &self,
        layer: u32,
    ) -> Option<orange_program::scene::automation::Link> {
        self.plan.as_ref()?;
        let event = self.last?;
        if matches!(event.trigger, Trigger::Countdown{layer:id,..}|Trigger::SlideshowEnd{layer:id,..} if layer==id)
        {
            Some(orange_program::scene::automation::Link::Automatic {
                revision: event.revision,
            })
        } else {
            None
        }
    }
    pub(super) fn active(&self) -> bool {
        self.plan.is_some()
    }
    pub(super) fn revision(&self) -> u64 {
        self.last.map_or(0, |e| e.revision)
    }
    pub(super) fn status(&self) -> Value {
        let Some(event) = self.last else {
            return Value::Null;
        };
        let mut value = json!({"event":event});
        if let Some(plan) = &self.plan {
            value["name"] = json!(plan.prepared.scene.name);
            value["captures"] = json!(plan.prepared.scene.bindings().len());
            value["remaining_ms"] = json!(
                plan.wall
                    .as_ref()
                    .map(clock::Deadline::remaining)
                    .or_else(|| plan.due.map(|n| n.saturating_sub(self.clock).div_ceil(48)))
            );
            if matches!(event.trigger, Trigger::After { .. }) {
                value["delay_controls"] = true.into();
                if let Some(change) = event.delay_change.filter(|c| c.paused) {
                    value["remaining_ms"] = change.remaining_48k.div_ceil(48).into();
                }
            }
            value["immediate"] = plan.immediate.into();
        }
        value
    }
}

impl Prepared {
    // Only an off-air renderer can receive a neutral pose. The on-air
    // speaker owns the shared renderer during a transition.
    pub(super) fn warm_host(&self, sample: u64, last_pose: &mut Option<u64>) {
        if let Some(feed) = &self.host
            && Arc::strong_count(feed) == 1
            && last_pose.is_none_or(|t| sample.saturating_sub(t) >= 4800)
        {
            feed.request(orange_avatar::layer::pose(0, 0));
            *last_pose = Some(sample);
        }
    }
}

impl Switcher {
    // The last emitted block may be fractional. A natural end still
    // drains the media delay. A pause or another buffering period does
    // not count towards the end of the clip.
    pub(super) fn media_deadline(
        &self,
        media: &[super::Playback],
        previous: Option<u64>,
        layer: u32,
        sample: u64,
        delay_ms: u16,
        due: &mut Option<u64>,
    ) -> bool {
        let Some(p) = media
            .iter()
            .find(|p| p.layer == layer && !p.repeat && p.error.is_none())
        else {
            return false;
        };
        if p.paused || p.buffering {
            *due = None;
        } else if p.finished {
            due.get_or_insert(sample.saturating_add(u64::from(delay_ms) * 48));
        } else {
            let left = p.duration.saturating_sub(p.position);
            *due = previous
                .filter(|_| left <= self.profile.rate.samples() as u64)
                .map(|at| {
                    at.saturating_add(left)
                        .saturating_add(u64::from(delay_ms) * 48)
                });
        }
        true
    }
}

impl State {
    pub(super) fn can_arm(&self, req: Request) -> Result<Option<clock::Deadline>, &'static str> {
        if !req.trigger.valid()
            || req.expected != self.version
            || req.expected == u64::MAX
            || self.automation.revision() != req.prior
            || req.prior == u64::MAX
            || self.automation.active()
            || self.timers.pending()
            || self.slides.pending()
            || self.playlist.busy()
            || self.pending.is_some()
            || self.applying.is_some()
            || self.active.is_none()
            || self.command.is_some()
        {
            return Err(CHANGED);
        }
        req.transition.validate()?;
        if let Trigger::SlideshowEnd {
            layer,
            duration_ms,
            slides_revision,
        } = req.trigger
            && (slides_revision != self.slides.revision
                || !self.active.as_ref().is_some_and(|(scene, _)| {
                    scene
                        .finite_slideshows()
                        .any(|(id, show)| id == layer && show.duration_ms() == duration_ms)
                })
                || self
                    .slides
                    .deadline(self.scene_start, layer, duration_ms)
                    .is_some_and(|due| due <= self.automation.clock))
        {
            return Err("automatic slideshow changed");
        }
        if let Trigger::Countdown {
            layer,
            seconds,
            timer_revision,
        } = req.trigger
            && (timer_revision != self.timers.revision
                || !self
                    .active
                    .as_ref()
                    .is_some_and(|(scene, _)| scene.countdowns().any(|c| c == (layer, seconds)))
                || self
                    .timers
                    .deadline(self.scene_start, layer, seconds)
                    .is_some_and(|d| d <= self.automation.clock))
        {
            return Err("automatic countdown changed");
        }
        if let Trigger::MediaEnd {
            layer,
            media_revision,
        } = req.trigger
            && (media_revision != self.media_revision
                || !self.media.iter().any(|m| {
                    m.layer == layer
                        && !m.repeat
                        && !m.finished
                        && m.error.is_none()
                        && m.duration > 0
                }))
        {
            return Err("automatic media changed");
        }
        // Validate before opening devices and again after activation.
        clock::Deadline::arm(req.trigger)
    }
}

impl Switcher {
    fn log_auto(&self, state: &mut State, phase: Phase, sample: u64) {
        let e = state.automation.last.as_mut().expect("scheduled take");
        e.phase = phase;
        if phase != Phase::Armed {
            e.delay_change = None;
        }
        e.sample_48k = sample;
        if phase == Phase::Triggered {
            e.triggered_48k = Some(sample);
        }
        if let Some(history) = &self.reporter {
            history.observe(&json!({"auto_scene_event":e}));
        }
    }
    pub(super) fn auto_result(&self, state: &mut State, phase: Phase, sample: u64) {
        if state
            .automation
            .last
            .is_some_and(|e| e.phase == Phase::Triggered)
        {
            self.log_auto(state, phase, sample);
        }
    }
    pub(super) fn arm_locked(
        &self,
        s: &mut State,
        request: Request,
        slot: Arc<str>,
        mut next: Box<Prepared>,
    ) -> Result<u64, &'static str> {
        let wall = s.can_arm(request)?;
        let clock = s.automation.clock;
        let due = match request.trigger {
            Trigger::AtTime { .. } => None,
            Trigger::After { seconds } => Some(
                clock
                    .checked_add(48000 * u64::from(seconds))
                    .ok_or(CHANGED)?,
            ),
            Trigger::MediaEnd { .. } => None,
            Trigger::SlideshowEnd {
                layer, duration_ms, ..
            } => s.slides.deadline(s.scene_start, layer, duration_ms),
            Trigger::Countdown { layer, seconds, .. } => {
                s.timers.deadline(s.scene_start, layer, seconds)
            }
        };
        let revision = request.prior + 1;
        next.transition = request.transition;
        s.automation.last = Some(Event {
            revision,
            mix_slot: next.mix_recall.map(|e| e.slot),
            origin_version: request.expected,
            target: next.scene.id,
            trigger: request.trigger,
            transition: request.transition,
            armed_48k: clock,
            sample_48k: clock,
            triggered_48k: None,
            triggered_unix_ms: None,
            delay_change: None,
            early: false,
            phase: Phase::Armed,
        });
        s.automation.plan = Some(Plan {
            slot,
            gate: request.gate,
            prepared: next,
            due,
            wall,
            immediate: false,
            last_pose: None,
        });
        s.take_failed = false;
        s.mix_take_failed = false;
        self.log_auto(s, Phase::Armed, clock);
        Ok(revision)
    }

    // A release can race the last device check and arrive just after the
    // slot became an armed take. Keep the private reservation ID until fire.
    pub(super) fn release_armed(&self, slot: &str) {
        let mut state = self.state.lock().unwrap();
        if state
            .automation
            .plan
            .as_ref()
            .is_some_and(|p| p.slot.as_ref() == slot)
        {
            let cancelled = state.automation.plan.take();
            let clock = state.automation.clock;
            self.log_auto(&mut state, Phase::Cancelled, clock);
            drop(state);
            drop(cancelled);
        }
    }

    pub fn finish_auto(&self) {
        let mut state = self.state.lock().unwrap();
        self.end_playlist(&mut state, orange_program::scene::playlist::Phase::Ended);
        if state
            .automation
            .last
            .is_some_and(|e| matches!(e.phase, Phase::Armed | Phase::Triggered))
        {
            let unused = state.automation.plan.take();
            let clock = state.automation.clock;
            self.log_auto(&mut state, Phase::Ended, clock);
            drop(state);
            drop(unused);
        }
    }

    // Apply between programme blocks under the same lock as advance_auto.
    // Each edit invalidates previous commands, including "take now".
    pub fn adjust_delay(
        &self,
        revision: u64,
        gate: u64,
        action: DelayAction,
    ) -> Result<u64, &'static str> {
        let mut state = self.state.lock().unwrap();
        let automation = &mut state.automation;
        let clock = automation.clock;
        let event = automation.last.as_mut().ok_or(CHANGED)?;
        let plan = automation.plan.as_mut().ok_or(CHANGED)?;
        let Trigger::After { seconds } = event.trigger else {
            return Err(CHANGED);
        };
        if event.revision != revision
            || plan.gate != gate
            || plan.immediate
            || event.phase != Phase::Armed
        {
            return Err(CHANGED);
        }
        let next = revision.checked_add(1).ok_or(CHANGED)?;
        let held = event.delay_change.filter(|c| c.paused);
        let mut paused = held.is_some();
        let mut left = held
            .map(|c| c.remaining_48k)
            .or_else(|| plan.due?.checked_sub(clock))
            .filter(|&n| n > 0)
            .ok_or(CHANGED)?;
        match action {
            DelayAction::Pause if !paused => paused = true,
            DelayAction::Resume if paused => paused = false,
            DelayAction::Extend => {
                left = left
                    .checked_add(u64::from(EXTEND_SECONDS) * 48_000)
                    .filter(|&n| n <= MAX_DELAY_SAMPLES)
                    .ok_or(CHANGED)?;
            }
            DelayAction::Restart => left = u64::from(seconds) * 48_000,
            _ => return Err(CHANGED),
        }
        plan.due = if paused {
            None
        } else {
            Some(clock.checked_add(left).ok_or(CHANGED)?)
        };
        event.revision = next;
        event.delay_change = Some(DelayChange {
            action,
            paused,
            remaining_48k: left,
        });
        self.log_auto(&mut state, Phase::Armed, clock);
        Ok(next)
    }

    pub fn control_auto(
        &self,
        revision: u64,
        now: bool,
        gate: Option<u64>,
    ) -> Result<(), &'static str> {
        let mut state = self.state.lock().unwrap();
        if state.automation.revision() != revision {
            return Err(CHANGED);
        }
        let plan = state.automation.plan.as_mut().ok_or(CHANGED)?;
        if now {
            if gate != Some(plan.gate) {
                return Err("standby changed");
            }
            plan.immediate = true;
        } else {
            let cancelled = state.automation.plan.take();
            let clock = state.automation.clock;
            self.log_auto(&mut state, Phase::Cancelled, clock);
            drop(state);
            drop(cancelled);
        }
        Ok(())
    }

    // The caller holds a standby permit through this decision. A manual
    // media command already admitted for this frame takes precedence.
    #[cfg(test)]
    pub fn advance_auto(&self, sample: u64, gate: Option<u64>, delay_ms: u16) -> bool {
        self.advance_checked(sample, gate, delay_ms, |_| false)
    }

    pub fn advance_checked(
        &self,
        sample: u64,
        gate: Option<u64>,
        delay_ms: u16,
        mix_ready: impl FnOnce(super::MixRecall) -> bool,
    ) -> bool {
        let mut lock = self.state.lock().unwrap();
        let state = &mut *lock;
        state.automation.clock = sample;
        if let Some(event) = state.commit_timer(sample, gate)
            && let Some(history) = &self.reporter
        {
            history.observe(&json!({"scene_timer_event":event}));
        }
        if state.playlist.busy() {
            self.advance_playlist(state, sample, gate, delay_ms);
            return state.playlist.stopping();
        }
        let Some(plan) = state.automation.plan.as_mut() else {
            return false;
        };
        let event = state.automation.last.as_mut().unwrap();
        if let Trigger::SlideshowEnd {
            layer, duration_ms, ..
        } = event.trigger
        {
            plan.due = state.slides.deadline(state.scene_start, layer, duration_ms);
        }
        if let Trigger::Countdown { layer, seconds, .. } = event.trigger {
            plan.due = state.timers.deadline(state.scene_start, layer, seconds);
        }
        let mut observed = None;
        let cancel = if Some(plan.gate) != gate {
            Some(Phase::Covered)
        } else if plan
            .prepared
            .mix_recall
            .is_some_and(|edit| !mix_ready(edit))
        {
            // A changed mix must cancel even a paused or indefinite wait.
            // Never fall back to a picture-only take.
            Some(Phase::MixChanged)
        } else if state.command.is_some() {
            return false;
        } else if let Some(deadline) = &plan.wall {
            match deadline.poll() {
                Ok((now, due)) => {
                    observed = Some(now);
                    plan.due = due.then_some(sample);
                    None
                }
                Err(phase) => Some(phase),
            }
        } else if let Trigger::MediaEnd { layer, .. } = event.trigger {
            (!self.media_deadline(
                &state.media,
                state.media_sample,
                layer,
                sample,
                delay_ms,
                &mut plan.due,
            ))
            .then_some(Phase::SourceChanged)
        } else {
            None
        };
        if let Some(reason) = cancel {
            let unused = state.automation.plan.take();
            self.log_auto(state, reason, sample);
            drop(lock);
            drop(unused);
            return false;
        }
        if !plan.immediate && plan.due.is_none_or(|d| sample < d) {
            plan.prepared.warm_host(sample, &mut plan.last_pose);
            return false;
        }
        event.early = plan.immediate;
        event.triggered_unix_ms = observed;
        let next = state.automation.plan.take().unwrap();
        state.pending = Some(*next.prepared);
        self.log_auto(state, Phase::Triggered, sample);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenes::{Scene, Transition};
    use orange_program::scene::media::{Format, Playback};

    fn media() -> Playback {
        Playback {
            fades: Default::default(),
            trim: Default::default(),
            file_duration: 44760,
            sends: None,
            layer: 4,
            format: Format::Wav,
            peak: 0,
            position: 0,
            duration: 44760,
            paused: false,
            finished: false,
            loops: 0,
            buffering: false,
            repeat: false,
            error: None,
            audio: Default::default(),
        }
    }
    fn active() -> Switcher {
        let s = Switcher::default();
        s.published(&Scene::new(1, "A".into()), 0);
        s.advance_auto(1920, Some(2), 0);
        s
    }
    fn arm(s: &Switcher, trigger: Trigger, prior: u64) -> u64 {
        let b = Scene::new(2, "B".into());
        let id = "9".repeat(32);
        let req = Request {
            expected: 0,
            gate: 2,
            prior,
            trigger,
            transition: Transition::default(),
        };
        let reservation = s.reserve_preload(id.clone(), 0, 2).unwrap();
        reservation
            .install(s.load_assets(b.clone()).unwrap())
            .unwrap();
        let (permit, next) = s.reserve_auto(&id, req, &b).unwrap();
        permit.schedule(req, s.activate(next).unwrap()).unwrap()
    }
    fn phase(s: &Switcher) -> Phase {
        let e: Event = serde_json::from_value(s.status()["automatic"]["event"].clone()).unwrap();
        assert!(e.valid());
        e.phase
    }
    fn with_slides() -> Switcher {
        use orange_program::scene::{
            Input,
            slideshow::{End, Show, Slide},
        };
        let mut scene = Scene::new(1, "Slides".into());
        scene
            .add(Input::Slideshow {
                show: Show {
                    slides: vec![Slide {
                        digest: "a".repeat(64),
                        duration_ms: 1501,
                    }],
                    end: End::Hide,
                    ..Default::default()
                },
            })
            .unwrap();
        let s = Switcher::default();
        s.published(&scene, 48000);
        s.advance_auto(72000, Some(2), 0);
        s
    }

    #[test]
    fn slideshow_end_arms_mid_page_rejects_stale_timing_and_fires_once() {
        let s = with_slides();
        let trigger = Trigger::SlideshowEnd {
            layer: 1,
            duration_ms: 1501,
            slides_revision: 0,
        };
        let request = |trigger| Request {
            expected: 0,
            gate: 2,
            prior: 0,
            trigger,
            transition: Transition::default(),
        };
        for bad in [
            Trigger::SlideshowEnd {
                layer: 1,
                duration_ms: 1501,
                slides_revision: 1,
            },
            Trigger::SlideshowEnd {
                layer: 2,
                duration_ms: 1501,
                slides_revision: 0,
            },
            Trigger::SlideshowEnd {
                layer: 1,
                duration_ms: 1500,
                slides_revision: 0,
            },
        ] {
            assert!(s.state.lock().unwrap().can_arm(request(bad)).is_err());
        }
        arm(&s, trigger, 0);
        assert_eq!(s.status()["automatic"]["remaining_ms"], 1001);
        let last = 48000 + 1501 * 48;
        s.advance_auto(last - 1, Some(2), 0);
        assert!(s.begin_frame(last - 1).is_none());
        s.advance_auto(last, Some(2), 0);
        let next = s.begin_frame(last).unwrap();
        s.published(&next.scene, last);
        assert_eq!(phase(&s), Phase::Applied);
        assert_eq!(s.status()["automatic"]["event"]["triggered_48k"], last);
        let ended = with_slides();
        ended.advance_auto(last, Some(2), 0);
        assert!(
            ended
                .state
                .lock()
                .unwrap()
                .can_arm(request(trigger))
                .is_err()
        );
    }

    #[test]
    fn slideshow_end_cancel_invalidates_review_and_queued_transport() {
        use orange_program::scene::slideshow::{Action, Edit, Link};
        let s = with_slides();
        let trigger = Trigger::SlideshowEnd {
            layer: 1,
            duration_ms: 1501,
            slides_revision: 0,
        };
        arm(&s, trigger, 0);
        let mut edit = Edit {
            link: Link::Free,
            action: Action::Pause,
            layer: 1,
            version: 0,
            revision: 0,
            gate: 2,
        };
        assert!(s.edit_slides(edit, 2).is_err());
        edit.link = Link::Automatic { revision: 1 };
        s.edit_slides(edit, 2).unwrap();
        s.control_auto(1, false, Some(2)).unwrap();
        let mut blank = Prepared::new(Scene::new(2, "Blank".into()), Some(&s)).unwrap();
        s.commit_slides(&mut blank, 73920, Some(2));
        assert_eq!(s.status()["slideshows"]["last"]["applied"], false);
        assert_eq!(s.status()["slideshows"]["items"][0]["paused"], false);
        assert!(
            s.edit_slides(
                Edit {
                    revision: 1,
                    ..edit
                },
                2
            )
            .is_err()
        );
        let covered = with_slides();
        arm(&covered, trigger, 0);
        covered.advance_auto(73920, None, 0);
        assert_eq!(phase(&covered), Phase::Covered);
        covered.advance_auto(135000, Some(4), 0);
        assert!(covered.begin_frame(135000).is_none());
    }

    #[test]
    fn scene_timer_never_restarts_when_armed_and_never_arms_after_zero() {
        use orange_program::scene::timer::Timer;
        let mut a = Scene::new(1, "A".into());
        a.add(orange_program::scene::Input::Timer {
            timer: Timer {
                countdown: Some(3),
                ..Default::default()
            },
        })
        .unwrap();
        let s = Switcher::default();
        s.published(&a, 48000);
        s.advance_auto(144000, Some(2), 0);
        let trigger = Trigger::Countdown {
            timer_revision: 0,
            layer: 1,
            seconds: 3,
        };
        arm(&s, trigger, 0);
        assert!(s.adjust_delay(1, 2, DelayAction::Pause).is_err());
        assert!(s.status()["automatic"]["delay_controls"].is_null());
        assert_eq!(s.status()["automatic"]["remaining_ms"], 1000);
        s.advance_auto(191999, Some(2), 0);
        assert!(s.begin_frame(191999).is_none());
        s.advance_auto(192000, Some(2), 0);
        assert!(s.begin_frame(192000).is_some());

        let s = Switcher::default();
        s.published(&a, 48000);
        s.advance_auto(192000, Some(2), 0);
        let request = Request {
            trigger,
            transition: Transition::default(),
            gate: 2,
            expected: 0,
            prior: 0,
        };
        assert_eq!(
            s.state.lock().unwrap().can_arm(request).map(|_| ()),
            Err("automatic countdown changed")
        );
        assert!(s.begin_frame(192000).is_none());
    }
    #[test]
    fn late_wall_take_is_discarded_even_if_an_early_take_was_queued() {
        let s = active();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let trigger = Trigger::AtTime {
            unix_seconds: now + 30,
            offset_minutes: 0,
        };
        arm(&s, trigger, 0);
        s.advance_auto(48000 * 120, Some(2), 0);
        assert_eq!(phase(&s), Phase::Armed);
        assert!(s.status()["automatic"]["remaining_ms"].as_u64().unwrap() > 0);
        s.control_auto(1, true, Some(2)).unwrap();
        s.state
            .lock()
            .unwrap()
            .automation
            .plan
            .as_mut()
            .unwrap()
            .wall
            .as_mut()
            .unwrap()
            .expire();
        s.advance_auto(48000 * 121, Some(2), 0);
        assert_eq!(phase(&s), Phase::Missed);
        assert!(s.begin_frame(48000 * 121).is_none());
        assert!(s.control_auto(1, true, Some(2)).is_err());
        arm(&s, trigger, 1);
        s.advance_auto(48000 * 122, None, 0);
        assert_eq!(phase(&s), Phase::Covered);
    }
    #[test]
    fn paused_relative_take_preserves_fractional_time_and_rejects_old_commands() {
        use DelayAction::*;
        let s = active();
        arm(&s, Trigger::After { seconds: 2 }, 0);
        s.advance_auto(25_920, Some(2), 0);
        assert!(s.adjust_delay(1, 2, Resume).is_err());
        assert!(s.adjust_delay(1, 3, Pause).is_err());
        assert_eq!(s.adjust_delay(1, 2, Pause), Ok(2));
        assert!(s.adjust_delay(1, 2, Restart).is_err());
        assert!(s.adjust_delay(2, 2, Pause).is_err());
        assert!(s.control_auto(1, true, Some(2)).is_err());
        assert!(s.control_auto(1, false, None).is_err());
        s.advance_auto(480_000, Some(2), 0);
        assert_eq!(phase(&s), Phase::Armed);
        assert_eq!(s.status()["automatic"]["remaining_ms"], 1500);
        assert_eq!(s.adjust_delay(2, 2, Extend), Ok(3));
        let mut event: Event =
            serde_json::from_value(s.status()["automatic"]["event"].clone()).unwrap();
        assert!(event.valid() && event.description().contains("仍暂停"));
        assert_eq!(event.delay_change.unwrap().remaining_48k, 552_000);
        event.delay_change.as_mut().unwrap().remaining_48k = 0;
        assert!(!event.valid());
        s.advance_auto(960_000, Some(2), 0);
        assert!(s.begin_frame(960_000).is_none());
        assert_eq!(s.adjust_delay(3, 2, Resume), Ok(4));
        s.advance_auto(1_511_999, Some(2), 0);
        assert_eq!(phase(&s), Phase::Armed);
        s.advance_auto(1_512_000, Some(2), 0);
        assert_eq!(phase(&s), Phase::Triggered);
        assert!(s.adjust_delay(4, 2, Restart).is_err());
        assert_eq!(s.begin_frame(1_512_000).unwrap().scene.id, 2);
    }

    #[test]
    fn restart_keeps_pause_and_standby_cancels_the_frozen_take() {
        use DelayAction::*;
        let s = active();
        arm(&s, Trigger::After { seconds: 1 }, 0);
        s.advance_auto(25_920, Some(2), 0);
        assert_eq!(s.adjust_delay(1, 2, Restart), Ok(2));
        assert_eq!(s.status()["automatic"]["remaining_ms"], 1000);
        assert_eq!(s.adjust_delay(2, 2, Pause), Ok(3));
        assert_eq!(s.adjust_delay(3, 2, Extend), Ok(4));
        assert_eq!(s.adjust_delay(4, 2, Restart), Ok(5));
        s.advance_auto(480_000, Some(2), 0);
        assert_eq!(s.status()["automatic"]["remaining_ms"], 1000);
        assert_eq!(phase(&s), Phase::Armed);
        s.advance_auto(481_920, None, 0);
        assert_eq!(phase(&s), Phase::Covered);
        assert!(s.adjust_delay(5, 2, Resume).is_err());
        assert!(s.begin_frame(483_840).is_none());
    }

    #[test]
    fn relative_edits_respect_limits_and_cannot_overrule_an_immediate_take() {
        use DelayAction::*;
        let s = active();
        arm(
            &s,
            Trigger::After {
                seconds: orange_program::end_timer::MAX_SECONDS,
            },
            0,
        );
        assert!(s.adjust_delay(1, 2, Extend).is_err());
        assert_eq!(s.adjust_delay(1, 2, Pause), Ok(2));
        s.control_auto(2, true, Some(2)).unwrap();
        assert!(s.adjust_delay(2, 2, Restart).is_err());
        s.advance_auto(3840, Some(2), 0);
        assert_eq!(phase(&s), Phase::Triggered);
        assert_eq!(s.begin_frame(3840).unwrap().scene.id, 2);
    }

    #[test]
    fn programmed_takes_use_the_clock_keep_their_frozen_target_and_only_fire_once() {
        let s = active();
        assert_eq!(arm(&s, Trigger::After { seconds: 2 }, 0), 1);
        assert!(s.reserve_preload("a".repeat(32), 0, 2).is_err());
        assert!(
            s.request(0, Scene::new(3, "C".into()), Transition::default())
                .is_err()
        );
        s.release_preload(None);
        assert!(s.control_auto(0, true, Some(2)).is_err());
        assert!(s.control_auto(1, true, Some(3)).is_err());
        s.advance_auto(96000, Some(2), 0);
        assert_eq!(phase(&s), Phase::Armed);
        assert!(s.begin_frame(96000).is_none());
        s.advance_auto(97920, Some(2), 0);
        assert_eq!(phase(&s), Phase::Triggered);
        let next = s.begin_frame(97920).unwrap();
        assert_eq!(next.scene.id, 2);
        assert_eq!(s.published(&next.scene, 97920), Some(1));
        assert_eq!(phase(&s), Phase::Applied);
        assert_eq!(s.status()["automatic"]["event"]["triggered_48k"], 97920);
        assert!(s.control_auto(1, false, None).is_err());
        s.advance_auto(99840, Some(2), 0);
        assert!(s.begin_frame(99840).is_none());
    }
    #[test]
    fn cancel_and_cover_cannot_be_undone_by_a_stale_command() {
        let s = active();
        let trigger = Trigger::After { seconds: 1 };
        arm(&s, trigger, 0);
        s.control_auto(1, false, None).unwrap();
        assert_eq!(phase(&s), Phase::Cancelled);
        arm(&s, trigger, 1);
        assert!(s.control_auto(1, false, None).is_err());
        s.advance_auto(49920, None, 0);
        assert_eq!(phase(&s), Phase::Covered);
        s.advance_auto(51840, Some(4), 0);
        assert!(s.begin_frame(51840).is_none());
        let other = active();
        arm(&other, trigger, 0);
        other.advance_auto(49920, Some(4), 0);
        assert!(other.begin_frame(49920).is_none());
        assert_eq!(phase(&other), Phase::Covered);
    }

    #[test]
    fn release_during_activation_and_stop_while_waiting_have_terminal_events() {
        let s = active();
        let trigger = Trigger::After { seconds: 45 };
        arm(&s, trigger, 0);
        s.release_preload(Some(&"a".repeat(32)));
        assert_eq!(phase(&s), Phase::Armed);
        s.release_preload(Some(&"9".repeat(32)));
        assert_eq!(phase(&s), Phase::Cancelled);
        arm(&s, trigger, 1);
        s.finish_auto();
        assert_eq!(phase(&s), Phase::Ended);
        assert!(s.control_auto(2, true, Some(2)).is_err());
    }

    #[test]
    fn cancelling_in_flight_activation_cannot_replace_a_new_reservation() {
        let s = active();
        let id = "c".repeat(32);
        let b = Scene::new(2, "B".into());
        let spec = Request {
            expected: 0,
            gate: 2,
            prior: 0,
            trigger: Trigger::After { seconds: 1 },
            transition: Default::default(),
        };
        s.reserve_preload(id.clone(), 0, 2)
            .unwrap()
            .install(s.load_assets(b.clone()).unwrap())
            .unwrap();
        let mut changed = b.clone();
        changed.background = [255, 0, 0];
        assert!(s.reserve_auto(&id, spec, &changed).is_err());
        assert!(
            s.reserve_auto(
                &id,
                Request {
                    trigger: Trigger::After { seconds: 0 },
                    ..spec
                },
                &b
            )
            .is_err()
        );
        let (permit, next) = s.reserve_auto(&id, spec, &b).unwrap();
        s.release_preload(Some(&id));
        s.reserve_preload(id.clone(), 0, 2)
            .unwrap()
            .install(s.load_assets(b).unwrap())
            .unwrap();
        assert!(permit.schedule(spec, next).is_err());
        assert_eq!(s.status()["preload"]["ready"], true);
        s.advance_auto(96000, Some(2), 0);
        assert!(s.begin_frame(96000).is_none());
    }

    #[test]
    fn natural_end_waits_for_the_last_partial_block_and_delayed_audio() {
        let s = active();
        s.state.lock().unwrap().media.push(media());
        arm(
            &s,
            Trigger::MediaEnd {
                layer: 4,
                media_revision: 0,
            },
            0,
        );
        {
            let mut state = s.state.lock().unwrap();
            state.media[0].paused = true;
            state.media[0].position = 44160;
            state.media_sample = Some(44160);
        }
        s.advance_auto(48000, Some(2), 100);
        assert!(s.begin_frame(48000).is_none());
        {
            let mut state = s.state.lock().unwrap();
            state.media[0].paused = false;
            state.media_sample = Some(48000);
        }
        s.advance_auto(49920, Some(2), 100);
        assert!(s.begin_frame(49920).is_none());
        s.state.lock().unwrap().media[0].finished = true;
        s.advance_auto(51840, Some(2), 100);
        assert!(s.begin_frame(51840).is_none());
        s.advance_auto(53760, Some(2), 100);
        assert!(s.begin_frame(53760).is_some());
    }

    #[test]
    fn repeating_or_failed_sources_never_trigger_media_end() {
        for failed in [false, true] {
            let s = active();
            s.state.lock().unwrap().media.push(media());
            arm(
                &s,
                Trigger::MediaEnd {
                    layer: 4,
                    media_revision: 0,
                },
                0,
            );
            {
                let mut state = s.state.lock().unwrap();
                if failed {
                    state.media[0].error = Some("private".into());
                } else {
                    state.media[0].repeat = true;
                }
            }
            s.advance_auto(96000, Some(2), 0);
            assert_eq!(phase(&s), Phase::SourceChanged);
            assert!(s.begin_frame(96000).is_none());
        }
    }
}

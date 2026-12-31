//! Bounded scene rotation. Keep an immutable script and only one prepared
//! successor. Asset decoding and device startup never run on the frame loop.
use super::automation::clock::Deadline;
use super::{Prepared, Scene, State, Switcher, Transition, Value, json};
use crate::Room;
use orange_program::mix::media_fade::{Origin, Scheduled, Spec};
use orange_program::scene::{
    MAX_SCENES,
    capture::Bindings,
    playlist::{Event, Hold, HoldWindow, MAX_ROUNDS, Operation, Phase},
};
use orange_program::scene::{
    automation::{Phase as TakePhase, Trigger},
    playlist::Start,
};
use serde::Deserialize;
use std::sync::Arc;

mod cue;
mod speech;
#[cfg(test)]
mod tests;

/// The frame loop signals a single terminal result after its last real
/// audio packet. Retain it across cancellation of the service select loop.
#[derive(Default)]
pub(crate) struct StopSignal {
    clean: std::sync::OnceLock<bool>,
    ready: tokio::sync::Notify,
}
impl StopSignal {
    pub fn publish(&self, clean: bool) {
        let _ = self.clean.set(clean);
        self.ready.notify_one();
    }
    pub async fn wait(&self) -> bool {
        loop {
            if let Some(value) = self.clean.get() {
                return *value;
            }
            self.ready.notified().await;
        }
    }
}

const CHANGED: &str = "playlist changed";
const INVALID: &str = "invalid playlist";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Item {
    scene: Scene,
    #[serde(default, deserialize_with = "crate::config::read_bindings")]
    captures: Bindings,
    hold: Hold,
    transition: Transition,
    #[serde(default)]
    cue: Option<cue::Cue>,
    #[serde(default)]
    media_fade: Option<Spec>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub expected: u64,
    pub gate: u64,
    pub prior: u64,
    pub automatic: u64,
    #[serde(default)]
    pub fade_revision: Option<u64>,
    pub rounds: u32,
    #[serde(default)]
    start_at: Option<Trigger>,
    #[serde(default)]
    finish_after: Option<Hold>,
    items: Vec<Item>,
    #[serde(default)]
    cards: Vec<orange_program::scene::card::Spec>,
    #[serde(default)]
    card_epoch: Option<u64>,
    #[serde(skip)]
    prepared: Vec<Arc<crate::cards::Images>>,
    #[serde(default)]
    narration: Option<speech::Consent>,
    #[serde(skip)]
    book: speech::Library,
}

impl Request {
    fn launch_deadline(&self) -> Result<Option<Deadline>, &'static str> {
        match self.start_at {
            None => Ok(None),
            Some(at @ Trigger::AtTime { .. }) => Deadline::arm(at).map_err(|_| CHANGED),
            Some(_) => Err(INVALID),
        }
    }
    pub fn validate(&mut self, actor: Option<&str>) -> Result<(), &'static str> {
        let _ = self.launch_deadline()?;
        if !(1..=MAX_SCENES).contains(&self.items.len()) || self.rounds > MAX_ROUNDS {
            return Err(INVALID);
        }
        if self.finish_after.is_some_and(|hold| {
            !hold.can_finish()
                || self.rounds == 0
                || self.items.last().is_none_or(|item| item.hold != hold)
        }) {
            return Err(INVALID);
        }
        if self.items.iter().any(|item| item.media_fade.is_some()) != self.fade_revision.is_some()
            || self
                .items
                .iter()
                .filter_map(|i| i.media_fade)
                .any(|f| !f.valid())
        {
            return Err(INVALID);
        }
        self.validate_cues()?;
        self.check_narration(actor)?;
        for item in &mut self.items {
            item.scene.bind(std::mem::take(&mut item.captures))?;
            item.transition.validate()?;
            if !item.hold.supports(&item.scene)
                || !item.hold.after_transition(item.transition)
                || item.scene.host().is_some_and(|key| Some(key) != actor)
            {
                return Err(INVALID);
            }
        }
        Ok(())
    }
}

struct Run {
    fade_revision: Option<u64>,
    book: speech::Library,
    images: Vec<Arc<crate::cards::Images>>,
    gate: u64,
    items: Arc<[Item]>,
    event: Event,
    // The ticket identifies this visit, even when consecutive rounds
    // prepare the same scene with identical bindings.
    ticket: Arc<()>,
    ready: Option<Box<Prepared>>,
    deadline: Option<u64>,
    launch: Option<Deadline>,
    paused: Option<u64>,
    early: bool,
    taking: bool,
    last_pose: Option<u64>,
    final_hold: bool,
}
impl Run {
    fn item(&self) -> &Item {
        &self.items[self.event.index as usize - 1]
    }
    fn hold(&self) -> Option<Hold> {
        if self.final_hold {
            self.event.finish_after
        } else {
            self.event.wait
        }
    }
    fn wait_for(&mut self, hold: Hold, sample: u64, scene_start: u64) {
        self.ticket = Arc::new(());
        self.last_pose = None;
        self.taking = false;
        self.early = false;
        self.deadline = match hold {
            Hold::Seconds { seconds } => Some(sample.saturating_add(u64::from(seconds) * 48000)),
            Hold::MediaEnd { .. } | Hold::Operator {} => None,
            Hold::SlideshowEnd { duration_ms, .. } => {
                Some(scene_start.saturating_add(u64::from(duration_ms) * 48))
            }
            Hold::Countdown { seconds, .. } => {
                Some(scene_start.saturating_add(u64::from(seconds) * 48_000))
            }
        };
    }
    fn hold_window(&self, sample: u64) -> Option<HoldWindow> {
        if self.taking || self.early || self.final_hold || self.launch.is_some() {
            return None;
        }
        let Hold::Seconds { seconds } = self.event.wait? else {
            return None;
        };
        // The event identifies the successor. Index 1 waits on the last
        // entry of the preceding round, even for a one-item repeat.
        let previous = if self.event.index == 1 {
            self.items.last()?
        } else {
            &self.items[self.event.index as usize - 2]
        };
        let Hold::Seconds {
            seconds: planned_seconds,
        } = previous.hold
        else {
            return None;
        };
        let clock = self.paused.unwrap_or(sample);
        let remaining = self.deadline?.checked_sub(clock)?;
        (remaining > 0).then_some(HoldWindow {
            planned_seconds,
            current_seconds: seconds,
            minimum_seconds: previous
                .cue
                .map_or(1, |cue| u32::from(cue.delay_seconds) + 1),
            remaining_48k: remaining,
        })
    }

    fn retime(&mut self, clock: u64, seconds: u32) -> Result<(), &'static str> {
        let window = self.hold_window(clock).ok_or(CHANGED)?;
        let left = window.remaining_after(seconds).ok_or(CHANGED)?;
        let deadline = self
            .paused
            .unwrap_or(clock)
            .checked_add(left)
            .ok_or(CHANGED)?;
        self.deadline = Some(deadline);
        self.event.retimed_from = Some(window.current_seconds);
        self.event.wait = Some(Hold::Seconds { seconds });
        Ok(())
    }
    fn due(&self, sample: u64) -> bool {
        self.paused.is_none() && (self.early || self.deadline.is_some_and(|d| sample >= d))
    }
    fn advance(&mut self, sample: u64, scene_start: u64) -> bool {
        let wait = self.item().hold;
        if self.event.index == self.event.total {
            if self.event.rounds != 0 && self.event.round >= self.event.rounds as u64 {
                return false;
            }
            self.event.round += 1;
            self.event.index = 1;
        } else {
            self.event.index += 1;
        }
        self.event.start = None;
        self.event.wait = Some(wait);
        self.event.transition = self.item().transition;
        self.event.target = self.item().scene.id;
        self.wait_for(wait, sample, scene_start);
        true
    }
}

#[derive(Default)]
pub(super) struct Playlist {
    active: Option<Run>,
    cue: Option<cue::Live>,
    cue_revision: u64,
    card_epoch: u64,
    last: Option<Event>,
}
impl Playlist {
    pub(super) fn visual_link(
        &self,
        layer: u32,
    ) -> Option<orange_program::scene::automation::Link> {
        let run = self.active.as_ref()?;
        if !run.taking
            && matches!(run.hold(),Some(Hold::Countdown{layer:id,..}|Hold::SlideshowEnd{layer:id,..}) if id==layer)
        {
            Some(orange_program::scene::automation::Link::Playlist {
                run: run.event.run,
                final_hold: run.final_hold,
            })
        } else {
            None
        }
    }
    pub(super) fn stopping(&self) -> bool {
        self.last.is_some_and(|e| e.phase == Phase::Stopping)
    }
    pub(super) fn busy(&self) -> bool {
        self.active.is_some() || self.stopping()
    }
    fn revision(&self) -> u64 {
        self.last.map_or(0, |e| e.revision)
    }
    pub(super) fn status(&self, sample: u64) -> Value {
        let Some(e) = self.last else {
            return Value::Null;
        };
        let mut view = json!({"event":e,"active":self.active.is_some()});
        self.describe_cue(&mut view, sample);
        if let Some(run) = &self.active {
            let item = run.item();
            view["final_hold"] = run.final_hold.into();
            if run.book.active() {
                view["narration"] =
                    json!({"preparing":run.book.pending.is_some(),"run":run.event.run});
            }
            view["target_name"] = json!(item.scene.name);
            if let Some(prior) = run.fade_revision
                && !run.final_hold
            {
                let mut lanes = [false; 3];
                for spec in run.items.iter().filter_map(|i| i.media_fade) {
                    for (lane, target) in lanes.iter_mut().zip(spec.targets.lanes()) {
                        *lane |= target.is_some();
                    }
                }
                view["media_fades"] = json!({"prior":prior,"lanes":lanes,"next":item.media_fade});
            }
            if !run.images.is_empty() {
                view["linked"] = true.into();
                view["next_delay_seconds"] = json!(item.cue.map(|c| c.delay_seconds));
            }
            view["captures"] = json!(item.scene.bindings().len());
            view["ready"] = run.ready.is_some().into();
            view["paused"] = run.paused.is_some().into();
            view["taking"] = run.taking.into();
            view["immediate"] = run.early.into();
            if let Some(window) = run.hold_window(sample) {
                view["hold_window"] = json!(window);
            }
            let clock = if matches!(run.hold(), Some(Hold::Seconds { .. })) {
                run.paused.unwrap_or(sample)
            } else {
                sample
            };
            view["remaining_ms"] = json!(
                run.launch
                    .as_ref()
                    .map(Deadline::remaining)
                    .or_else(|| run.deadline.map(|d| d.saturating_sub(clock).div_ceil(48)))
            );
        }
        view
    }
}

impl Switcher {
    fn log_playlist(&self, s: &mut State, phase: Phase) {
        let run = s.playlist.active.as_mut().unwrap();
        let awaiting_operator = run.hold().is_some_and(Hold::operator)
            && !run.taking
            && !run.early
            && matches!(
                phase,
                Phase::Loading | Phase::Ready | Phase::Paused | Phase::Resumed | Phase::KeepLive
            );
        let event = &mut run.event;
        event.awaiting_operator = awaiting_operator;
        if phase != Phase::Retimed {
            event.retimed_from = None;
        }
        event.revision += 1;
        event.phase = phase;
        event.sample_48k = s.automation.clock;
        event.version = s.version;
        s.playlist.last = Some(*event);
        if let Some(history) = &self.reporter {
            history.observe(&json!({"playlist_event":event}));
        }
    }
    pub(super) fn end_playlist(&self, s: &mut State, phase: Phase) {
        if s.playlist.active.is_some() {
            self.log_playlist(s, phase);
            if phase != Phase::Complete {
                s.playlist
                    .clear_cue("stopped", s.automation.clock, self.reporter.as_ref());
            }
            s.playlist.active = None;
        }
    }
    /// A chat trigger cannot take the card slot away from a playlist,
    /// including a delayed cue surviving its final take.
    pub(crate) fn keyword_ready(&self, version: u64) -> bool {
        let s = self.state.lock().unwrap();
        s.version == version
            && s.active.is_some()
            && s.pending.is_none()
            && s.applying.is_none()
            && !s.playlist.busy()
            && s.playlist.cue.is_none()
    }
    pub fn start_playlist(&self, request: Request) -> Result<u64, &'static str> {
        let mut s = self.state.lock().unwrap();
        if s.playlist.busy()
            || s.timers.pending()
            || s.slides.pending()
            || request.finish_after.is_some_and(|hold| {
                request.rounds == 0
                    || !hold.can_finish()
                    || request.items.last().is_none_or(|i| i.hold != hold)
            })
            || s.automation.active()
            || s.applying.is_some()
            || s.pending.is_some()
            || s.active.is_none()
            || s.preload.is_some()
            || s.command.is_some()
            || request.expected != s.version
            || request.automatic != s.automation.revision()
            || request.prior != s.playlist.revision()
            || !request.cards.is_empty()
            || request.narration.is_some() != request.book.pending.is_some()
            || request
                .card_epoch
                .is_some_and(|e| e != s.playlist.card_epoch || request.prepared.is_empty())
        {
            return Err(CHANGED);
        }
        // The review might have expired while rasterising linked cards.
        let launch = request.launch_deadline()?;
        let items: Arc<[Item]> = request.items.into();
        let first = items.first().ok_or(INVALID)?;
        let sample = s.automation.clock;
        let event = Event {
            start: request.start_at.map(|at| Start {
                at,
                fired_unix_ms: None,
                early: false,
            }),
            run: request.prior + 1,
            revision: request.prior,
            phase: Phase::Loading,
            round: 1,
            rounds: request.rounds,
            index: 1,
            total: items.len() as u32,
            target: first.scene.id,
            version: s.version,
            sample_48k: sample,
            transition: first.transition,
            wait: None,
            retimed_from: None,
            awaiting_operator: false,
            finish_after: request.finish_after,
        };
        s.playlist
            .clear_cue("replaced", sample, self.reporter.as_ref());
        s.playlist.active = Some(Run {
            fade_revision: request.fade_revision,
            book: request.book,
            images: request.prepared,
            gate: request.gate,
            items,
            event,
            ticket: Arc::new(()),
            ready: None,
            deadline: launch.is_none().then_some(sample),
            launch,
            paused: None,
            early: false,
            taking: false,
            last_pose: None,
            final_hold: false,
        });
        s.take_failed = false;
        self.log_playlist(&mut s, Phase::Loading);
        self.load_next.notify_one();
        Ok(event.run)
    }
    pub fn control_playlist(
        &self,
        id: u64,
        revision: u64,
        operation: Operation,
        gate: Option<u64>,
    ) -> Result<(), &'static str> {
        let mut s = self.state.lock().unwrap();
        let clock = s.automation.clock;
        let active = s
            .playlist
            .active
            .as_mut()
            .filter(|r| r.event.run == id)
            .ok_or(CHANGED)?;
        // Stop acts on the whole run. A stale Next can never skip two items.
        if operation == Operation::Stop {
            self.end_playlist(&mut s, Phase::Cancelled);
            return Ok(());
        }
        if operation == Operation::KeepLive && active.event.finish_after.is_some() {
            // Disarming cannot advance a scene or stop any output. It is
            // scoped to this run and is safe even during a transition.
            let final_hold = active.final_hold;
            let dismiss = final_hold && active.paused.is_some();
            active.event.finish_after = None;
            if dismiss {
                s.playlist
                    .clear_cue("stopped", clock, self.reporter.as_ref());
            }
            self.log_playlist(&mut s, Phase::KeepLive);
            if final_hold {
                self.end_playlist(&mut s, Phase::Complete);
            }
            return Ok(());
        }
        if active.taking
            || active.early
            || active.event.revision != revision
            || Some(active.gate) != gate
        {
            return Err(CHANGED);
        }
        let mut shift = 0;
        let phase = match operation {
            Operation::Pause if active.paused.is_none() && active.launch.is_none() => {
                active.paused = Some(clock);
                Phase::Paused
            }
            Operation::Resume => {
                let at = active.paused.take().ok_or(CHANGED)?;
                shift = clock.saturating_sub(at);
                if matches!(active.hold(), Some(Hold::Seconds { .. })) {
                    active.deadline = active
                        .deadline
                        .map(|d| d.saturating_add(clock.saturating_sub(at)));
                }
                Phase::Resumed
            }
            Operation::Retime { seconds } => {
                active.retime(clock, seconds)?;
                Phase::Retimed
            }
            Operation::Next | Operation::Release
                if !active.final_hold && active.ready.is_some() && active.paused.is_none() =>
            {
                // A normal early take must never acknowledge an operator hold,
                // and a delayed release must not cut through a timed step.
                let manual = active.hold().is_some_and(Hold::operator);
                if manual != (operation == Operation::Release) {
                    return Err(CHANGED);
                }
                active.early = true;
                if manual {
                    Phase::Released
                } else {
                    Phase::Early
                }
            }
            _ => return Err(CHANGED),
        };
        if shift > 0
            && let Some(c) = &mut s.playlist.cue
        {
            c.due = c.due.saturating_add(shift);
        }
        self.log_playlist(&mut s, phase);
        Ok(())
    }

    pub(super) fn advance_playlist(
        &self,
        s: &mut State,
        sample: u64,
        gate: Option<u64>,
        delay_ms: u16,
    ) {
        let Some(run) = &mut s.playlist.active else {
            return;
        };
        if Some(run.gate) != gate {
            self.end_playlist(s, Phase::Covered);
            return;
        }
        if run.taking {
            return;
        }
        // Poll even during loading, narration synthesis and pending media
        // operations. A late result must never re-arm a missed first visit.
        let mut observed = None;
        if let Some(deadline) = &run.launch {
            match deadline.poll() {
                Ok((now, due)) => {
                    observed = Some(now);
                    run.deadline = due.then_some(sample);
                }
                Err(reason) => {
                    self.end_playlist(
                        s,
                        if reason == TakePhase::Missed {
                            Phase::Missed
                        } else {
                            Phase::ClockChanged
                        },
                    );
                    return;
                }
            }
        }
        if let Some(prepared) = &run.ready {
            prepared.warm_host(sample, &mut run.last_pose);
        }
        if s.command.is_some() {
            return;
        }
        if let Some(Hold::SlideshowEnd { layer, duration_ms }) = run.hold() {
            run.deadline = s.slides.deadline(s.scene_start, layer, duration_ms);
        }
        if let Some(Hold::Countdown { layer, seconds }) = run.hold() {
            run.deadline = s.timers.deadline(s.scene_start, layer, seconds);
        }
        if let Some(Hold::MediaEnd { layer }) = run.hold()
            && !self.media_deadline(
                &s.media,
                s.media_sample,
                layer,
                sample,
                delay_ms,
                &mut run.deadline,
            )
        {
            self.end_playlist(s, Phase::SourceChanged);
            return;
        }
        // A natural advance waits for a line that has started. Explicit
        // Next still takes precedence, including during a long narration.
        if !run.early && s.playlist.cue.as_ref().is_some_and(|c| c.speaking()) {
            return;
        }
        if !run.due(sample) {
            return;
        }
        if run.final_hold {
            self.end_playlist(s, Phase::Stopping);
            return;
        }
        let Some(ready) = run.ready.take() else {
            return;
        };
        if let Some(start) = &mut run.event.start {
            start.fired_unix_ms = observed;
            start.early = run.early;
            run.launch = None;
        }
        run.taking = true;
        s.pending = Some(*ready);
        self.log_playlist(s, Phase::Triggered);
    }
    /// Called once by the audio loop after begin_frame has accepted the
    /// prepared scene. The transition's first frame is the cue boundary.
    pub(crate) fn playlist_fade(&self, sample: u64) -> Option<Scheduled> {
        let s = self.state.lock().unwrap();
        let run = s.playlist.active.as_ref()?;
        let applying = s.applying.as_ref()?;
        if !run.taking || applying.start != sample || applying.scene.id != run.item().scene.id {
            return None;
        }
        Some(Scheduled {
            prior: run.fade_revision?,
            gate: run.gate,
            origin: Origin {
                run: run.event.run,
                round: run.event.round,
                index: run.event.index,
                scene: applying.scene.id,
                requested: run.item().media_fade?,
            },
        })
    }
    pub(super) fn playlist_applied(&self, s: &mut State, sample: u64) {
        if !s.playlist.active.as_ref().is_some_and(|v| v.taking) {
            return;
        }
        self.log_playlist(s, Phase::Applied);
        s.playlist
            .applied(sample, s.version, self.reporter.as_ref());
        let run = s.playlist.active.as_mut().unwrap();
        if run.advance(sample, s.scene_start) {
            self.log_playlist(s, Phase::Loading);
            self.load_next.notify_one();
        } else if let Some(hold) = run.event.finish_after {
            run.final_hold = true;
            run.wait_for(hold, sample, s.scene_start);
            self.log_playlist(s, Phase::FinalHold);
        } else {
            self.end_playlist(s, Phase::Complete);
        }
    }

    fn job(&self) -> Option<Job> {
        let s = self.state.lock().unwrap();
        let r = s.playlist.active.as_ref()?;
        if r.ready.is_some() || r.taking || r.final_hold {
            return None;
        }
        Some(Job {
            script: r.book.pending.clone(),
            ticket: r.ticket.clone(),
            gate: r.gate,
            items: r.items.clone(),
            index: r.event.index as usize - 1,
        })
    }
    fn current(&self, job: &Job) -> bool {
        self.state
            .lock()
            .unwrap()
            .playlist
            .active
            .as_ref()
            .is_some_and(|r| Arc::ptr_eq(&r.ticket, &job.ticket))
    }
    fn install(&self, job: &Job, gate: Option<u64>, ready: Option<Box<Prepared>>) {
        let mut s = self.state.lock().unwrap();
        let Some(r) = s
            .playlist
            .active
            .as_mut()
            .filter(|r| Arc::ptr_eq(&job.ticket, &r.ticket) && !r.taking && r.ready.is_none())
        else {
            return;
        };
        if gate != Some(r.gate) {
            self.end_playlist(&mut s, Phase::Covered);
        } else if let Some(mut prepared) = ready {
            prepared.transition = r.event.transition;
            r.ready = Some(prepared);
            self.log_playlist(&mut s, Phase::Ready);
        } else {
            s.take_failed = true;
            self.end_playlist(&mut s, Phase::Failed);
        }
    }
}
#[derive(Clone)]
struct Job {
    script: Option<Arc<speech::Script>>,
    gate: u64,
    ticket: Arc<()>,
    items: Arc<[Item]>,
    index: usize,
}

pub(crate) async fn load(room: Arc<Room>, stopped: tokio::sync::watch::Receiver<bool>) {
    let Some(s) = room.scenes.as_ref() else {
        return;
    };
    loop {
        s.load_next.notified().await;
        let Some(job) = s.job() else { continue };
        let worker = room.clone();
        let task = job.clone();
        let stopping = stopped.clone();
        let loading = tokio::task::spawn_blocking(move || {
            let switcher = worker.scenes.as_ref()?;
            if !switcher.current(&task)
                || !switcher.prepare_narration(&task, || {
                    !*stopping.borrow()
                        && worker
                            .standby
                            .permit()
                            .is_ok_and(|p| p.revision() == task.gate)
                })
            {
                return None;
            }
            let scene = task.items[task.index].scene.clone();
            let assets = switcher.load_assets(scene).ok()?;
            // Check again both before subscribing and while waiting for a
            // device. Do not hold the frame lock across any device call.
            switcher
                .activate_while(assets, || {
                    !*stopping.borrow()
                        && worker.standby.permit().is_ok_and(|permit| {
                            permit.revision() == task.gate && switcher.current(&task)
                        })
                })
                .ok()
        });
        let result = tokio::time::timeout(std::time::Duration::from_secs(25), loading)
            .await
            .ok()
            .and_then(Result::ok)
            .flatten();
        let permit = room.standby.permit().ok();
        s.install(&job, permit.as_ref().map(|p| p.revision()), result);
    }
}

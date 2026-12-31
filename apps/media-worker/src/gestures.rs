//! Actions are scheduled on a specific live renderer and scene visit.
//! No renderer calls or encoding occur under this lock.
use crate::{ingest::Room, monitor, standby};
use orange_avatar::{FrameRequest, Gestures};
use orange_program::gesture::{
    Action, Edit, Event, Phase, Status,
    script::{Mark, Outcome, Receipt},
};

/// Present on frames of a scripted segment with timed visual actions.
/// The visit changes on a seek or repeat, including a jump to the same item.
#[derive(Clone, Copy)]
pub struct ScriptFrame {
    pub segment: Option<u8>,
    pub cycle: u64,
    pub visit: u64,
    pub mark: Option<Mark>,
}
use std::sync::Mutex;
#[cfg(test)]
mod tests;

// A viewer reaction has no independent queue. Its lifetime is the visible
// reply, and its only opportunity to start is the first graphic sample.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reaction {
    pub edit: Edit,
    pub start: u64,
}

pub(crate) struct Cues {
    pub script: Option<ScriptFrame>,
    pub reaction: Option<Reaction>,
}

#[derive(Default)]
pub struct Controller(Mutex<State>);

#[derive(Default)]
struct State {
    clock: u64,
    scope: Option<Scope>,
    revision: u64,
    queued: Option<Action>,
    scripted: Option<u64>,
    reaction: Option<Reaction>,
    cue: Option<Receipt>,
    last: Option<Event>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Scope {
    pid: u32,
    controls: Gestures,
    scene: Option<u64>,
    cover: u64,
    host: u64,
}

impl Scope {
    fn live(
        room: &Room,
        standby: standby::Frame,
        host: u64,
        renderer: Option<(u32, Gestures)>,
    ) -> Option<Self> {
        let (pid, controls) = renderer?;
        if standby.active
            || room.handoff.role_command(host).is_err()
            || pid == 0
            || (controls.greet_ms == 0 && !controls.blink)
        {
            return None;
        }
        let scene = match &room.scenes {
            Some(s) => Some(s.gesture_visit()?),
            None => None,
        };
        Some(Self {
            pid,
            controls,
            scene,
            cover: standby.revision(),
            host,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Picture {
    pub pose: FrameRequest,
    pub earliest: u64,
}
impl State {
    fn status(&self) -> Option<Status> {
        let scope = self.scope?;
        Some(Status {
            revision: self.revision,
            greet_ms: scope.controls.greet_ms,
            blink: scope.controls.blink,
            pending: self.queued.is_some(),
            last: self.last,
        })
    }
    fn enqueue(&mut self, edit: Edit, cover: u64, host: u64) -> Result<u64, &'static str> {
        const STALE: &str = "presenter gesture changed";
        let scope = self.scope.ok_or(STALE)?;
        if scope.cover != cover
            || scope.host != host
            || !self.status().is_some_and(|s| s.allows(edit))
        {
            return Err(STALE);
        }
        self.revision = self.revision.checked_add(1).ok_or(STALE)?;
        self.queued = Some(edit.action);
        Ok(self.revision)
    }
    fn finish(&mut self, sample: u64, reason: Phase) -> Option<Event> {
        let e = self.last.as_mut().filter(|e| e.phase == Phase::Running)?;
        self.scripted = None;
        self.reaction = None;
        e.phase = if reason == Phase::Completed && e.rendered_48k.is_none() {
            Phase::Missed
        } else {
            reason
        };
        e.end_48k = Some(sample);
        Some(*e)
    }
    fn start(&mut self, scope: Scope, at: u64, action: Action, visit: Option<u64>) {
        self.scripted = visit;
        let duration_ms = if action == Action::Blink {
            200
        } else {
            scope.controls.greet_ms
        };
        self.last = Some(Event {
            action,
            revision: self.revision,
            phase: Phase::Running,
            sample_48k: at,
            duration_ms,
            rendered_48k: None,
            end_48k: None,
        });
    }

    fn trigger(
        &mut self,
        scope: Option<Scope>,
        at: u64,
        frame: ScriptFrame,
        mark: Mark,
        manual: bool,
        ended: &mut Option<Event>,
    ) -> Receipt {
        let mut result = Receipt {
            segment: frame.segment,
            cycle: frame.cycle,
            visit: frame.visit,
            mark,
            sample_48k: at,
            outcome: Outcome::Unavailable,
            gesture_revision: None,
        };
        let Some(scope) = scope else { return result };
        let running = self.last.filter(|e| e.phase == Phase::Running);
        result.outcome = if manual
            || (running.is_some() && self.scripted.is_none() && self.reaction.is_none())
        {
            Outcome::ManualPriority
        } else if mark.action == Action::Stop {
            if let Some(active) = running {
                result.gesture_revision = Some(active.revision);
                *ended = self.finish(at, Phase::Stopped);
                self.revision = self.revision.saturating_add(1);
                Outcome::Stopped
            } else {
                Outcome::Idle
            }
        } else if self.status().is_some_and(|s| {
            s.allows(Edit {
                revision: self.revision,
                action: mark.action,
            })
        }) {
            if running.is_some() {
                *ended = self.finish(at, Phase::Stopped);
            }
            self.revision = self.revision.saturating_add(1);
            self.start(scope, at, mark.action, Some(frame.visit));
            result.gesture_revision = Some(self.revision);
            Outcome::Started
        } else {
            Outcome::Unsupported
        };
        result
    }

    #[cfg(test)]
    fn advance(&mut self, scope: Option<Scope>, pose: FrameRequest) -> (Picture, Option<Event>) {
        let (picture, ended, _) = self.tick(scope, pose, None);
        (picture, ended)
    }

    #[cfg(test)]
    fn tick(
        &mut self,
        scope: Option<Scope>,
        pose: FrameRequest,
        script: Option<ScriptFrame>,
    ) -> (Picture, Option<Event>, Option<Receipt>) {
        self.compose(
            scope,
            pose,
            Cues {
                script,
                reaction: None,
            },
        )
    }

    fn compose(
        &mut self,
        scope: Option<Scope>,
        mut pose: FrameRequest,
        Cues { script, reaction }: Cues,
    ) -> (Picture, Option<Event>, Option<Receipt>) {
        let at = pose.sample_48k;
        self.clock = at;
        let mut ended = None;
        if self.scope != scope {
            self.scope = scope;
            self.revision = self.revision.saturating_add(1);
            self.queued = None;
            ended = self.finish(at, Phase::Cancelled);
        } else if let Some(active) = self.last.filter(|e| e.phase == Phase::Running) {
            if at.saturating_sub(active.sample_48k) >= u64::from(active.duration_ms) * 48 {
                ended = self.finish(at, Phase::Completed);
            } else if (self.scripted.is_some() && self.scripted != script.map(|f| f.visit))
                || (self.reaction.is_some() && self.reaction != reaction)
            {
                // Changing the owning visit or withdrawing the reply only
                // releases the action that belonged to it.
                ended = self.finish(at, Phase::Cancelled);
                if self.queued.is_none() {
                    self.revision = self.revision.saturating_add(1);
                }
            }
        }
        let manual = self.queued.take();
        if let (Some(scope), Some(action)) = (scope, manual) {
            if let Some(previous) = self.finish(at, Phase::Stopped) {
                ended = Some(previous);
            }
            if action != Action::Stop {
                self.start(scope, at, action, None);
            }
        }
        let mut cue = None;
        if let Some(frame) = script
            && let Some(mark) = frame.mark
            && !self
                .cue
                .is_some_and(|prior| prior.visit == frame.visit && prior.mark.at_ms >= mark.at_ms)
        {
            cue = Some(self.trigger(scope, at, frame, mark, manual.is_some(), &mut ended));
            self.cue = cue;
        }
        // A manual request or fresh script mark always wins this sample.
        // A stale or occupied presenter still allows the text to appear.
        if let (Some(scope), Some(r)) = (scope, reaction)
            && r.start == at
            && manual.is_none()
            && cue.is_none()
            && self.status().is_some_and(|s| s.allows_reaction(r.edit))
            && let Some(next) = self.revision.checked_add(1)
        {
            self.revision = next;
            self.start(scope, at, r.edit.action, None);
            self.reaction = Some(r);
        }
        let mut earliest = 0;
        if let Some(scope) = scope
            && let Some(e) = self.last.filter(|e| e.phase == Phase::Running)
        {
            earliest = e.sample_48k;
            match e.action {
                Action::Greet => {
                    let elapsed = at.saturating_sub(e.sample_48k);
                    pose.greeting = true;
                    pose.greeting_ms = (elapsed / 48) as u32;
                    if scope.controls.eased {
                        let duration = u64::from(e.duration_ms) * 48;
                        let edge = (duration / 2).clamp(1, 11520);
                        let t = elapsed.min(duration.saturating_sub(elapsed)).min(edge) as f64
                            / edge as f64;
                        pose.greeting_strength = Some((100. * t * t * (3. - 2. * t)).round() as u8);
                    }
                }
                Action::Blink => pose.blink = true,
                Action::Stop => unreachable!(),
            }
        }
        (Picture { pose, earliest }, ended, cue)
    }
}

impl Controller {
    pub fn cue(&self) -> Option<Receipt> {
        self.0.lock().unwrap().cue
    }
    pub fn snapshot(&self) -> Option<Status> {
        self.0.lock().unwrap().status()
    }
    pub fn request(&self, edit: Edit, cover: u64, host: u64) -> Result<u64, &'static str> {
        self.0.lock().unwrap().enqueue(edit, cover, host)
    }
    pub fn picture(
        &self,
        room: &Room,
        standby: standby::Frame,
        host: u64,
        renderer: Option<(u32, Gestures)>,
        pose: FrameRequest,
        cues: Cues,
    ) -> Picture {
        let scope = Scope::live(room, standby, host, renderer);
        let (picture, ended, cue) = self.0.lock().unwrap().compose(scope, pose, cues);
        if let Some(receipt) = cue {
            monitor::report(serde_json::json!({"gesture_cue_event":receipt}));
        }
        if let Some(event) = ended {
            monitor::report(serde_json::json!({"gesture_event":event}));
        }
        picture
    }
    /// Seal an interrupted local action before the session journal closes.
    pub fn close(&self, step: u64) {
        let mut s = self.0.lock().unwrap();
        let end = s.clock.saturating_add(step);
        s.scope = None;
        s.queued = None;
        if let Some(event) = s.finish(end, Phase::Cancelled) {
            drop(s);
            monitor::report(serde_json::json!({"gesture_event":event}));
        }
    }
    pub fn encoded(&self, sample: u64, matching: bool) {
        if !matching {
            return;
        }
        let mut state = self.0.lock().unwrap();
        if let Some(e) = &mut state.last
            && e.phase == Phase::Running
            && e.rendered_48k.is_none()
            && sample >= e.sample_48k
        {
            e.rendered_48k = Some(sample);
        }
    }
}

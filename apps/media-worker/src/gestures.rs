//! Actions are scheduled on a specific live renderer and scene visit.
//! No renderer calls or encoding occur under this lock.
use crate::{ingest::Room, monitor, standby};
use orange_avatar::{FrameRequest, Gestures};
use orange_program::gesture::{Action, Edit, Event, Phase, Status};
use std::sync::Mutex;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct Controller(Mutex<State>);

#[derive(Default)]
struct State {
    clock: u64,
    scope: Option<Scope>,
    revision: u64,
    queued: Option<Action>,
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
        e.phase = if reason == Phase::Completed && e.rendered_48k.is_none() {
            Phase::Missed
        } else {
            reason
        };
        e.end_48k = Some(sample);
        Some(*e)
    }
    fn advance(
        &mut self,
        scope: Option<Scope>,
        mut pose: FrameRequest,
    ) -> (Picture, Option<Event>) {
        let at = pose.sample_48k;
        self.clock = at;
        let mut ended = None;
        if self.scope != scope {
            self.scope = scope;
            self.revision = self.revision.saturating_add(1);
            self.queued = None;
            ended = self.finish(at, Phase::Cancelled);
        }
        let mut earliest = 0;
        if let Some(scope) = scope {
            if let Some(action) = self.queued.take() {
                ended = self.finish(at, Phase::Stopped);
                if action != Action::Stop {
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
            }
            if let Some(e) = self.last.filter(|e| e.phase == Phase::Running) {
                let elapsed = at.saturating_sub(e.sample_48k);
                let duration = u64::from(e.duration_ms) * 48;
                if elapsed >= duration {
                    ended = self.finish(at, Phase::Completed);
                } else {
                    earliest = e.sample_48k;
                    match e.action {
                        Action::Greet => {
                            pose.greeting = true;
                            pose.greeting_ms = (elapsed / 48) as u32;
                            if scope.controls.eased {
                                // Ease a direct rotation or morph. Authored clips
                                // continue sampling their own transform curves.
                                let edge = (duration / 2).clamp(1, 11520);
                                let t =
                                    elapsed.min(duration - elapsed).min(edge) as f64 / edge as f64;
                                pose.greeting_strength =
                                    Some((100. * t * t * (3. - 2. * t)).round() as u8);
                            }
                        }
                        Action::Blink => pose.blink = true,
                        Action::Stop => unreachable!(),
                    }
                }
            }
        }
        (Picture { pose, earliest }, ended)
    }
}

impl Controller {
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
    ) -> Picture {
        let scope = Scope::live(room, standby, host, renderer);
        let (picture, ended) = self.0.lock().unwrap().advance(scope, pose);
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

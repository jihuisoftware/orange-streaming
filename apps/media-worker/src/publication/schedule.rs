//! Explicitly timed changes for an existing deferred-publication session.
//! A start grant is scoped to the reviewed programme and exact route delta.
use super::{Context, Controller, Permit, Room, Value, confirmed, json, monitor, selection};
use crate::scenes::Deadline;
use orange_program::{
    end_timer::publication::{Action, Event, Phase},
    scene::automation::{Phase as ClockPhase, Trigger},
};

#[cfg(test)]
mod tests;
mod windows;

const CHANGED: &str = "publish selection changed";
const REVIEW: &str = "publication review required";

struct Pending {
    deadline: Deadline,
    cutoff: Option<Deadline>,
    // Indices point into the immutable configuration of this worker.
    event: Event,
    context: Option<Context>,
}
#[derive(Default)]
pub(super) struct State {
    pub(super) revision: u64,
    pending: Vec<Pending>,
    last: Option<Event>,
}

pub(super) fn ready(s: &Value) -> bool {
    s["recording"]["state"] == "recording"
        && s["source"] == "publishing"
        && s["end_timer"]["remaining_ms"] != 0
        && (s["mode"] == "external"
            || (s["mode"] == "scene"
                && s["standby"]["active"] == false
                && !s["scene"]["capture_issues"]
                    .as_object()
                    .is_some_and(|v| !v.is_empty())
                && !s["programme"]["encoder_health"]
                    .as_array()
                    .is_some_and(|v| v.iter().any(|h| h["recovering"] == true))))
}
fn delta(active: &[bool], wanted: &[bool]) -> Result<(Action, Vec<u8>), &'static str> {
    if active.len() != wanted.len() || active.len() > 16 {
        return Err(CHANGED);
    }
    let mut action = None;
    let mut numbers = vec![];
    for (i, (&old, &new)) in active.iter().zip(wanted).enumerate() {
        if old == new {
            continue;
        }
        let current = if new { Action::Enable } else { Action::Stop };
        if action.is_some_and(|op| op != current) {
            return Err("mixed publication schedule");
        }
        action = Some(current);
        numbers.push((i + 1) as u8);
    }
    Ok((action.ok_or(CHANGED)?, numbers))
}

impl State {
    pub(super) fn next(&self, expected: u64) -> Result<u64, &'static str> {
        if self.revision != expected {
            return Err(CHANGED);
        }
        expected.checked_add(1).ok_or(CHANGED)
    }
}

impl Pending {
    fn decision(&self, snapshot: Option<&Value>) -> Option<(Phase, Option<u64>)> {
        if let Some(expected) = &self.context {
            let context = snapshot.filter(|s| ready(s)).and_then(Context::read);
            if context.as_ref() != Some(expected) {
                return Some((Phase::Changed, None));
            }
        }
        match self.deadline.poll() {
            Ok((_, false)) => None,
            Ok((ms, true)) => {
                if let Some(end) = &self.cutoff {
                    match end.poll() {
                        Ok((_, false)) => {}
                        Ok((_, true)) | Err(ClockPhase::Missed) => {
                            return Some((Phase::Missed, None));
                        }
                        Err(_) => return Some((Phase::ClockChanged, None)),
                    }
                }
                Some((Phase::Applied, Some(ms)))
            }
            // An anomalous clock must neither launch an unattended stream
            // nor leave a route transmitting past its scheduled cutoff.
            Err(_) if self.event.action == Action::Stop => Some((Phase::SafeStop, None)),
            Err(ClockPhase::Missed) => Some((Phase::Missed, None)),
            Err(_) => Some((Phase::ClockChanged, None)),
        }
    }
    fn update(&self, mut current: Vec<bool>) -> Vec<bool> {
        for &n in &self.event.numbers {
            current[n as usize - 1] = self.event.action == Action::Enable;
        }
        current
    }
}
fn active(room: &Room) -> Vec<bool> {
    room.switches.iter().map(|s| s.enabled()).collect()
}

impl Controller {
    pub(crate) fn schedule(
        &self,
        room: &Room,
        expected: u64,
        ids: Vec<String>,
        permit: Option<Permit>,
        at: Trigger,
        until: Option<Trigger>,
    ) -> Result<Value, &'static str> {
        let mut state = self.state.lock().unwrap();
        let revision = state.next(expected)?;
        if revision == u64::MAX {
            return Err(CHANGED);
        }
        let routes = &room.config.destinations;
        let desired = selection(routes.iter().map(|d| d.id.as_str()), &ids)?;
        let (action, numbers) = delta(&active(room), &desired)?;
        if state.reserved(&numbers) {
            return Err("publication target reserved");
        }
        let cutoff = windows::cutoff(action, at, until)?;
        let context = if action == Action::Enable {
            let snapshot = crate::snapshot(room, false, None, None);
            let current = Context::read(&snapshot);
            if !ready(&snapshot) || !confirmed(permit, current.clone(), self.now()) {
                return Err(REVIEW);
            }
            Some(current.ok_or(REVIEW)?)
        } else {
            None
        };
        let deadline = Deadline::arm(at)
            .ok()
            .flatten()
            .ok_or("invalid publication clock")?;
        let event = Event {
            revision,
            action,
            numbers,
            paired_at: until,
            at,
            phase: Phase::Armed,
            applied_unix_ms: None,
        };
        if !event.valid() {
            return Err(CHANGED);
        }
        monitor::report(json!({"publication_schedule_event":event}));
        state.pending.push(Pending {
            deadline,
            cutoff,
            event,
            context,
        });
        state.revision = revision;
        Ok(json!({"publication_revision":revision}))
    }
    pub(crate) fn cancel_schedule(
        &self,
        room: &Room,
        expected: u64,
        id: Option<u64>,
        stop_now: bool,
    ) -> Result<Value, &'static str> {
        let mut state = self.state.lock().unwrap();
        let next = state.next(expected)?;
        let index = state.find(id, stop_now)?;
        if stop_now {
            // Ending a live window can only remove its approved routes.
            let mask = state.pending[index].update(active(room));
            Self::switch(room, &mask);
            state.complete(index, Phase::StoppedEarly, None);
        } else {
            state.complete(index, Phase::Cancelled, None);
        }
        state.revision = next;
        Ok(json!({"publication_revision":next}))
    }
    pub(crate) fn tick(&self, room: &Room, stop: &tokio::sync::watch::Receiver<bool>) {
        let mut state = self.state.lock().unwrap();
        if !state.armed() {
            return;
        }
        // Stops never depend on a valid input. Start checks share one live
        // snapshot per tick, even when several destinations start together.
        for action in [Action::Stop, Action::Enable] {
            let snapshot = (action == Action::Enable
                && state.pending.iter().any(|p| p.context.is_some()))
            .then(|| crate::snapshot(room, false, None, None));
            for i in (0..state.pending.len()).rev() {
                let plan = &state.pending[i];
                if plan.event.action != action {
                    continue;
                }
                let Some((phase, at)) = plan.decision(snapshot.as_ref()) else {
                    continue;
                };
                if *stop.borrow() {
                    return;
                }
                if matches!(phase, Phase::Applied | Phase::SafeStop) {
                    let mask = plan.update(active(room));
                    Self::switch(room, &mask);
                }
                state.complete(i, phase, at);
                state.revision = state.revision.saturating_add(1);
            }
        }
    }
    pub(crate) fn detach_cards(&self, cards: &crate::cards::Controller) {
        // A background handoff fences late card work even if the live picture
        // had no card. Never refresh an unrelated edit or a visible removal.
        let mut state = self.state.lock().unwrap();
        let Some((before, after)) = cards.detach() else {
            return;
        };
        for plan in &mut state.pending {
            if let Some(Context {
                programme: super::Programme::Scene { card_revision, .. },
                ..
            }) = &mut plan.context
                && *card_revision == Some(before)
            {
                *card_revision = Some(after);
            }
        }
    }
    pub(crate) fn finish_schedule(&self) {
        let mut state = self.state.lock().unwrap();
        while state.armed() {
            state.complete(0, Phase::Ended, None);
        }
    }
}

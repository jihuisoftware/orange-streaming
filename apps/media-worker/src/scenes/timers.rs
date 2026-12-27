//! Timer edits are admitted against a specific visit, standby gate and
//! automation binding. Commit under the frame lock before testing deadlines.
#[cfg(test)]
mod tests;
use super::{Input, Scene, State, Switcher, Value, json};
use orange_program::scene::timer::live::{Anchor, Edit, Event, Link};

const CHANGED: &str = "scene timer changed";

#[derive(Clone, Copy)]
struct Slot {
    layer: u32,
    countdown: Option<u32>,
    anchor: Anchor,
}

#[derive(Default)]
pub(super) struct Bank {
    pub(super) revision: u64,
    entries: Vec<Slot>,
    queued: Option<Edit>,
    cancelled: bool,
}

impl Bank {
    pub(super) fn begin(&mut self, scene: &Scene) {
        self.entries.clear();
        self.revision = 0;
        self.queued = None;
        self.cancelled = false;
        for l in &scene.layers {
            if let Input::Timer { timer } = &l.input
                && [l.landscape, l.portrait]
                    .iter()
                    .any(|v| v.visible && v.opacity > 0)
            {
                self.entries.push(Slot {
                    layer: l.id,
                    countdown: timer.countdown,
                    anchor: Anchor::default(),
                });
            }
        }
    }
    pub(super) fn pending(&self) -> bool {
        self.queued.is_some()
    }
    fn get(&self, layer: u32) -> Option<Slot> {
        self.entries.iter().find(|s| s.layer == layer).copied()
    }
    pub(super) fn deadline(&self, origin: u64, layer: u32, seconds: u32) -> Option<u64> {
        self.get(layer)?
            .anchor
            .deadline(seconds)
            .map(|n| origin.saturating_add(n))
    }
    pub(super) fn anchors(&self) -> impl Iterator<Item = (u32, Anchor)> + '_ {
        self.entries.iter().map(|s| (s.layer, s.anchor))
    }
}

impl State {
    fn timer_link(&self, layer: u32) -> Link {
        self.automation
            .timer_link(layer)
            .or_else(|| self.playlist.timer_link(layer))
            .unwrap_or(Link::Free)
    }
    pub(super) fn timer_status(
        &self,
        automatic: &mut Value,
        playlist: &mut Value,
    ) -> (Value, Value) {
        let now = self.automation.clock.saturating_sub(self.scene_start);
        let mut countdowns = vec![];
        let mut items = vec![];
        for t in &self.timers.entries {
            let link = self.timer_link(t.layer);
            let reading = t.anchor.display(now, t.countdown);
            if let Some(seconds) = t.countdown {
                let left = t.anchor.remaining(now, seconds).div_ceil(48);
                countdowns.push(json!({"layer":t.layer,"seconds":seconds,"remaining_ms":left,"paused":t.anchor.paused}));
                if t.anchor.paused
                    && let Some(view) = match link {
                        Link::Automatic { .. } => Some(&mut *automatic),
                        Link::Playlist { .. } => Some(&mut *playlist),
                        Link::Free => None,
                    }
                {
                    view["timer_paused"] = true.into();
                    view["remaining_ms"] = left.into();
                }
            }
            items.push(json!({"layer":t.layer,"countdown":t.countdown,"reading":reading,"paused":t.anchor.paused,"link":link}));
        }
        (
            json!(countdowns),
            json!({"revision":self.timers.revision,"pending":self.timers.pending(),"cancelled":self.timers.cancelled,"items":items}),
        )
    }

    fn allowed(&self, edit: Edit, gate: Option<u64>) -> bool {
        gate == Some(edit.gate)
            && self.version == edit.version
            && self.active.is_some()
            && self.pending.is_none()
            && self.applying.is_none()
            && !self.playlist.stopping()
            && self.timer_link(edit.layer) == edit.link
    }

    pub(super) fn commit_timer(&mut self, sample: u64, gate: Option<u64>) -> Option<Event> {
        let edit = self.timers.queued.take()?;
        let now = sample.saturating_sub(self.scene_start);
        let allowed = self.allowed(edit, gate);
        let t = self
            .timers
            .entries
            .iter_mut()
            .find(|s| s.layer == edit.layer)?;
        let next = t
            .anchor
            .change(now, t.countdown, edit.link, edit.action)
            .filter(|_| allowed);
        self.timers.cancelled = next.is_none();
        if let Some(next) = next {
            t.anchor = next;
        }
        Some(Event {
            version: edit.version,
            revision: self.timers.revision,
            layer: edit.layer,
            countdown: t.countdown,
            action: edit.action,
            link: edit.link,
            applied: next.is_some(),
            sample_48k: sample,
            reading: t.anchor.display(now, t.countdown),
            paused: t.anchor.paused,
        })
    }
}

impl Switcher {
    pub fn edit_timer(&self, edit: Edit, gate: u64) -> Result<u64, &'static str> {
        let mut state = self.state.lock().unwrap();
        if !state.allowed(edit, Some(gate))
            || state.timers.pending()
            || state.timers.revision != edit.revision
        {
            return Err(CHANGED);
        }
        let t = state.timers.get(edit.layer).ok_or(CHANGED)?;
        let next = state
            .automation
            .clock
            .saturating_add(self.profile.rate.samples() as u64);
        t.anchor
            .change(
                next.saturating_sub(state.scene_start),
                t.countdown,
                edit.link,
                edit.action,
            )
            .ok_or(CHANGED)?;
        state.timers.revision = edit.revision.checked_add(1).ok_or(CHANGED)?;
        state.timers.queued = Some(edit);
        Ok(state.timers.revision)
    }
}

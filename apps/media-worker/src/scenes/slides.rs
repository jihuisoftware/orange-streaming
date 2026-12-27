//! Transport is relative to one visit. A newer take, cover or stale
//! revision cannot operate a slideshow with the same layer number.
#[cfg(test)]
mod tests;
use super::{Prepared, Scene, State, Switcher, Value, json};
use orange_program::scene::{
    Layer,
    slideshow::{Anchor, Edit, Event, Show},
};
use std::collections::BTreeMap;

const CHANGED: &str = "slideshow changed";
#[derive(Default)]
pub(super) struct Bank {
    revision: u64,
    queued: Option<Edit>,
    anchors: BTreeMap<u32, Anchor>,
    last: Option<Event>,
}
impl Bank {
    pub(super) fn pending(&self) -> bool {
        self.queued.is_some()
    }
    fn anchor(&self, id: u32, show: &Show) -> Anchor {
        self.anchors
            .get(&id)
            .copied()
            .unwrap_or_else(|| show.initial())
    }
}

fn visible(l: &Layer) -> bool {
    [l.landscape, l.portrait]
        .into_iter()
        .any(|layout| layout.visible && layout.opacity > 0)
}

impl State {
    pub(super) fn slide_status(&self, scene: &Scene) -> Value {
        let now = self.automation.clock.saturating_sub(self.scene_start);
        let items: Vec<_> = scene
            .layers
            .iter()
            .filter(|l| visible(l))
            .filter_map(|l| {
                let show = l.slideshow()?;
                let anchor = self.slides.anchor(l.id, show);
                let pos = show.at(anchor.elapsed(now))?;
                Some(
                    json!({"layer":l.id,"total":show.slides.len(),"page":pos.index+1,
                "remaining_ms":pos.remaining_ms,"paused":anchor.paused,"finished":pos.finished,
                "hidden":pos.hidden,"end":show.end}),
                )
            })
            .collect();
        json!({"revision":self.slides.revision,"pending":self.slides.pending(),"items":items,"last":self.slides.last})
    }
    fn show_for(&self, edit: Edit) -> Option<&Show> {
        self.active
            .as_ref()?
            .0
            .layers
            .iter()
            .find(|l| l.id == edit.layer && visible(l))?
            .slideshow()
    }
    fn accepts_slide_edit(&self, edit: Edit, gate: Option<u64>) -> bool {
        gate == Some(edit.gate)
            && self.version == edit.version
            && self.pending.is_none()
            && self.applying.is_none()
            && !self.playlist.stopping()
    }
}

impl Switcher {
    pub(crate) fn edit_slides(&self, edit: Edit, gate: u64) -> Result<u64, &'static str> {
        let mut s = self.state.lock().unwrap();
        if s.slides.pending()
            || s.slides.revision != edit.revision
            || !s.accepts_slide_edit(edit, Some(gate))
        {
            return Err(CHANGED);
        }
        let show = s.show_for(edit).ok_or(CHANGED)?;
        let now = s.automation.clock.saturating_sub(s.scene_start);
        s.slides
            .anchor(edit.layer, show)
            .change(show, now, edit.action)
            .ok_or(CHANGED)?;
        s.slides.revision = edit.revision.checked_add(1).ok_or(CHANGED)?;
        s.slides.queued = Some(edit);
        Ok(s.slides.revision)
    }

    pub(crate) fn commit_slides(&self, scene: &mut Prepared, sample: u64, gate: Option<u64>) {
        let mut s = self.state.lock().unwrap();
        let Some(edit) = s.slides.queued.take() else {
            return;
        };
        let Some(show) = s.show_for(edit) else { return };
        let elapsed = sample.saturating_sub(s.scene_start);
        let previous = s.slides.anchor(edit.layer, show);
        let next = previous
            .change(show, elapsed, edit.action)
            .filter(|_| s.accepts_slide_edit(edit, gate));
        let current = next.unwrap_or(previous);
        let pos = show
            .at(current.elapsed(elapsed))
            .expect("validated active slideshow");
        let event = Event {
            version: edit.version,
            revision: s.slides.revision,
            layer: edit.layer,
            sample_48k: sample,
            action: edit.action,
            applied: next.is_some(),
            page: pos.index as u8 + 1,
            total: show.slides.len() as u8,
            paused: current.paused,
        };
        if let Some(anchor) = next {
            scene.wide.set_slideshow(edit.layer, anchor);
            scene.tall.set_slideshow(edit.layer, anchor);
            s.slides.anchors.insert(edit.layer, anchor);
        }
        s.slides.last = Some(event);
        drop(s);
        if let Some(history) = &self.reporter {
            history.observe(&json!({"slideshow_event":event}));
        }
    }
}

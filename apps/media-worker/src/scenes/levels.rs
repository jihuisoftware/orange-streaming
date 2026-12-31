//! A whole group belongs to one live scene visit. Validate every requested
//! view before changing either compositor. The original scene stays immutable
//! for idempotent takes, loop re-entry and preloaded successors.
use super::{Canvas, Prepared, Scene, State, Switcher};
use orange_program::scene::live_layers::{
    CANVASES, Change, Edit, Event, Fade, Level, Row, Source, Status, valid_batch,
};
use std::collections::BTreeMap;

mod placement;
#[cfg(test)]
mod tests;
const CHANGED: &str = "layer mix changed";

#[derive(Default)]
pub(super) struct Bank {
    placement: placement::Bank,
    revision: u64,
    queued: Option<Edit>,
    levels: BTreeMap<(u32, Canvas), Fade>,
    previous: Vec<Change>,
    last: Option<Event>,
}
impl Bank {
    pub(super) fn picture_floor(&self) -> u64 {
        self.last
            .as_ref()
            .map(|e| e.sample_48k)
            .max(self.placement.last.as_ref().map(|e| e.sample_48k))
            .unwrap_or_default()
    }

    pub(super) fn pending(&self) -> bool {
        self.queued.is_some() || self.placement.queued.is_some()
    }
    fn fade(&self, id: u32, canvas: Canvas) -> Fade {
        self.levels.get(&(id, canvas)).copied().unwrap_or_default()
    }
}

impl Switcher {
    fn level(
        &self,
        s: &State,
        layer: &orange_program::scene::Layer,
        canvas: Canvas,
    ) -> Option<Level> {
        let base = layer.layout(canvas);
        if !self.canvases.contains(&canvas)
            || !base.visible
            || base.opacity == 0
            || (layer.overlay && self.clean_only == Some(canvas))
        {
            return None;
        }
        let elapsed = s.automation.clock.saturating_sub(s.scene_start);
        Some(
            s.levels
                .fade(layer.id, canvas)
                .reading(elapsed, base.opacity),
        )
    }
    pub(super) fn layer_status(&self, s: &State, scene: &Scene) -> Status {
        let rows = scene
            .layers
            .iter()
            .rev()
            .filter_map(|layer| {
                let source = Source::for_layer(layer)?;
                let landscape = self.level(s, layer, Canvas::Landscape);
                let portrait = self.level(s, layer, Canvas::Portrait);
                (landscape.is_some() || portrait.is_some()).then_some(Row {
                    layer: layer.id,
                    source,
                    overlay: layer.overlay,
                    landscape,
                    portrait,
                })
            })
            .collect();
        Status {
            revision: s.levels.revision,
            pending: s.levels.pending(),
            rows,
            previous: s.levels.previous.clone(),
            last: s.levels.last.clone(),
        }
    }

    fn can_adjust(s: &State, version: u64, expected: u64, gate: Option<u64>) -> bool {
        Some(expected) == gate
            && s.version == version
            && s.active.is_some()
            && s.pending.is_none()
            && s.applying.is_none()
            && !s.playlist.stopping()
    }
    pub(crate) fn edit_layers(&self, edit: Edit, gate: u64) -> Result<u64, &'static str> {
        self.queue_levels(&mut self.state.lock().unwrap(), edit, gate)
    }

    fn queue_levels(&self, s: &mut State, edit: Edit, gate: u64) -> Result<u64, &'static str> {
        if !valid_batch(&edit.changes, edit.fade_ms) {
            return Err("invalid layer mix");
        }
        if !Self::can_adjust(s, edit.version, edit.gate, Some(gate))
            || s.levels.pending()
            || edit.revision != s.levels.revision
        {
            return Err(CHANGED);
        }
        self.validate_levels(s, &edit.changes)?;
        s.levels.revision = edit.revision.checked_add(1).ok_or(CHANGED)?;
        s.levels.queued = Some(edit);
        Ok(s.levels.revision)
    }

    fn validate_levels(&self, s: &State, changes: &[Change]) -> Result<(), &'static str> {
        let scene = &s.active.as_ref().ok_or(CHANGED)?.0;
        for change in changes {
            let layer = scene
                .layers
                .iter()
                .find(|l| l.id == change.layer)
                .ok_or(CHANGED)?;
            Source::for_layer(layer).ok_or(CHANGED)?;
            for canvas in CANVASES {
                if let Some(value) = change.value(canvas)
                    && self
                        .level(s, layer, canvas)
                        .is_none_or(|level| level.target == value)
                {
                    return Err(CHANGED);
                }
            }
        }
        Ok(())
    }

    fn apply_levels(
        s: &mut State,
        current: &mut Prepared,
        sample: u64,
        edit: Edit,
        applied: bool,
    ) -> Event {
        if applied {
            let elapsed = sample.saturating_sub(s.scene_start);
            let bank = &mut s.levels;
            bank.previous.clear();
            for change in &edit.changes {
                let mut inverse = Change {
                    layer: change.layer,
                    ..Default::default()
                };
                for canvas in CANVASES {
                    let Some(target) = change.value(canvas) else {
                        continue;
                    };
                    let fade = bank.levels.entry((change.layer, canvas)).or_default();
                    inverse.set(canvas, fade.target());
                    *fade = fade.retarget(elapsed, target, edit.fade_ms);
                    let mixer = match canvas {
                        Canvas::Landscape => &mut current.wide,
                        Canvas::Portrait => &mut current.tall,
                    };
                    mixer.set_layer_fade(change.layer, *fade);
                }
                bank.previous.push(inverse);
            }
        }
        let event = Event {
            version: edit.version,
            revision: s.levels.revision,
            sample_48k: sample,
            applied,
            fade_ms: edit.fade_ms,
            changes: edit.changes,
        };
        s.levels.last = Some(event.clone());
        event
    }

    pub(crate) fn commit_layers(&self, current: &mut Prepared, sample: u64, gate: Option<u64>) {
        let mut s = self.state.lock().unwrap();
        let (position, levels) = if let Some(edit) = s.levels.placement.queued.take() {
            let (position, levels) = Self::apply_placement(&mut s, current, sample, gate, edit);
            (Some(position), levels)
        } else if let Some(edit) = s.levels.queued.take() {
            let applied = Self::can_adjust(&s, edit.version, edit.gate, gate);
            // Never undo a newer independent fade with an older layout.
            if applied {
                s.levels.placement.undo_levels = false;
            }
            (
                None,
                Some(Self::apply_levels(&mut s, current, sample, edit, applied)),
            )
        } else {
            return;
        };
        drop(s);
        if let Some(history) = &self.reporter {
            if let Some(event) = position {
                history.observe(&serde_json::json!({"placement_event":event}));
            }
            if let Some(event) = levels {
                history.observe(&serde_json::json!({"layer_mix_event":event}));
            }
        }
    }
}

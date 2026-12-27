//! Live copy belongs to one visit. Keep it out of the scene identity used
//! by idempotent takes, the worker status and the persistent event stream.
#[cfg(test)]
mod tests;
use super::{Input, Prepared, Scene, State, Switcher, Value, json};
use orange_program::scene::{
    Layer, PreparedText,
    live_text::{Action, Edit, Event, Target},
};
use std::collections::BTreeMap;

const CHANGED: &str = "scene text changed";
const INVALID: &str = "invalid scene text";

pub(crate) struct Staged {
    target: Target,
    action: Action,
    next: Override,
    graphics: PreparedText,
}

#[derive(Default, Clone)]
struct Override {
    text: Option<String>,
    hidden: bool,
}

#[derive(Default)]
pub(super) struct Bank {
    revision: u64,
    layers: BTreeMap<u32, Override>,
    queued: Option<Staged>,
    last: Option<Event>,
    finished: [Vec<u32>; 2],
}

fn editable(layer: &Layer) -> bool {
    !layer.locked
        && matches!(layer.input, Input::Text { .. })
        && [layer.landscape, layer.portrait]
            .iter()
            .any(|v| v.visible && v.opacity > 0)
}

impl Bank {
    pub(super) fn pending(&self) -> bool {
        self.queued.is_some()
    }

    pub(super) fn status(&self, scene: &Scene) -> Value {
        let items=scene.layers.iter().filter(|l|editable(l)).map(|l|{
            let entry=self.layers.get(&l.id);
            json!({"layer":l.id,"scroll":l.ticker.is_some(),"once":l.ticker.is_some_and(|t|!t.repeat),
                "landscape":l.landscape.visible&&l.landscape.opacity>0,
                "portrait":l.portrait.visible&&l.portrait.opacity>0,
                "finished":self.finished.each_ref().map(|ids|ids.contains(&l.id)),
                "hidden":entry.is_some_and(|v|v.hidden),
                "custom":entry.is_some_and(|v|v.text.is_some())})
        }).collect::<Vec<_>>();
        json!({"revision":self.revision,"pending":self.pending(),"items":items,"last":self.last})
    }
}

impl State {
    fn text_layer(&self, target: Target) -> Result<&Layer, &'static str> {
        if self.pending.is_some()
            || self.applying.is_some()
            || self.playlist.stopping()
            || self.version != target.version
            || self.texts.revision != target.revision
            || self.texts.pending()
        {
            return Err(CHANGED);
        }
        self.active
            .as_ref()
            .and_then(|(scene, _)| {
                scene
                    .layers
                    .iter()
                    .find(|l| l.id == target.layer && editable(l))
            })
            .ok_or(CHANGED)
    }
}

impl Switcher {
    pub(crate) fn prepare_text(&self, edit: Edit) -> Result<Staged, &'static str> {
        if !edit.valid() {
            return Err(INVALID);
        }
        // Keep font loading, glyph rasterization and allocation out of the
        // frame and standby locks. Only one expensive preparation at a time.
        let _guard = self
            .preparing
            .try_lock()
            .map_err(|_| "scene change pending")?;
        let target = edit.target;
        let (layer, mut next) = {
            let state = self.state.lock().unwrap();
            (
                state.text_layer(target)?.clone(),
                state
                    .texts
                    .layers
                    .get(&target.layer)
                    .cloned()
                    .unwrap_or_default(),
            )
        };
        match edit.action {
            Action::Replace => {
                next.text = edit.text;
                next.hidden = false;
            }
            Action::Hide if !next.hidden => next.hidden = true,
            Action::Show if next.hidden || layer.ticker.is_some() => next.hidden = false,
            Action::Restore if next.text.is_some() => next = Override::default(),
            _ => return Err(CHANGED),
        }
        let Input::Text { text, .. } = &layer.input else {
            return Err(CHANGED);
        };
        let value = (!next.hidden).then(|| next.text.as_deref().unwrap_or(text));
        let graphics =
            PreparedText::new(&layer, value, self.profile.resolution).map_err(|_| INVALID)?;
        Ok(Staged {
            target,
            action: edit.action,
            next,
            graphics,
        })
    }

    pub(crate) fn enqueue_text(&self, staged: Staged) -> Result<u64, &'static str> {
        let mut state = self.state.lock().unwrap();
        state.text_layer(staged.target)?;
        state.texts.revision = staged.target.revision.checked_add(1).ok_or(CHANGED)?;
        state.texts.queued = Some(staged);
        Ok(state.texts.revision)
    }

    pub(crate) fn commit_text(&self, current: &mut Prepared, sample: u64, gate: Option<u64>) {
        let mut state = self.state.lock().unwrap();
        let elapsed = sample.saturating_sub(state.scene_start);
        if state.applying.is_none() {
            for (ids, canvas) in state
                .texts
                .finished
                .iter_mut()
                .zip([&current.wide, &current.tall])
            {
                ids.clear();
                ids.extend(canvas.finished_tickers(elapsed));
            }
        }
        let Some(staged) = state.texts.queued.take() else {
            return;
        };
        let target = staged.target;
        let applied = Some(target.gate) == gate
            && state.version == target.version
            && state.pending.is_none()
            && state.applying.is_none()
            && !state.playlist.stopping()
            && staged
                .graphics
                .apply(&mut current.wide, &mut current.tall, elapsed)
                .is_ok();
        if applied {
            for ids in &mut state.texts.finished {
                ids.retain(|id| *id != target.layer);
            }
            state.texts.layers.insert(target.layer, staged.next);
        }
        let event = Event {
            version: target.version,
            revision: state.texts.revision,
            layer: target.layer,
            action: staged.action,
            applied,
            sample_48k: sample,
        };
        state.texts.last = Some(event);
        drop(state);
        if let Some(history) = &self.reporter {
            history.observe(&json!({"scene_text_event":event}));
        }
    }
}

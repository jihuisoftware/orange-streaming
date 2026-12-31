//! Schedule one atomic set of on-air placements. The original scene keeps
//! ownership of source bindings and motion. Re-entry gets a fresh bank.
use super::{BTreeMap, CANVASES, Canvas, Prepared, Scene, Source, State, Switcher};
use orange_program::scene::{
    Layer, Rect,
    live_layers::placement::{Change, Edit, Event, Goal, Move, Status, View, valid},
    motion::Clock,
};

mod memory;

const CHANGED: &str = "placement changed";

#[derive(Default)]
pub(super) struct Bank {
    revision: u64,
    memories: orange_program::scene::live_layers::placement::memory::Bank,
    pub(super) queued: Option<Edit>,
    active: BTreeMap<(u32, Canvas), Move>,
    previous: Vec<Change>,
    pub(super) undo_levels: bool,
    pub(super) last: Option<Event>,
}

fn authored(layer: &Layer, canvas: Canvas, elapsed: u64) -> Rect {
    let base = layer.layout(canvas).bounds;
    layer
        .motion
        .get(canvas)
        .map_or(base, |track| track.at(base, Clock::Running(elapsed)).0)
}

impl Bank {
    fn target(&self, layer: u32, canvas: Canvas) -> Goal {
        self.active
            .get(&(layer, canvas))
            .map_or(Goal::Authored {}, |m| m.goal())
    }
    fn current(&self, layer: &Layer, canvas: Canvas, elapsed: u64) -> Rect {
        let base = authored(layer, canvas, elapsed);
        self.active
            .get(&(layer.id, canvas))
            .map_or(base, |m| m.at(elapsed, base))
    }
}

impl Switcher {
    pub(in crate::scenes) fn placement_status(&self, s: &State, scene: &Scene) -> Status {
        let elapsed = s.automation.clock.saturating_sub(s.scene_start);
        let bank = &s.levels.placement;
        let mut views = vec![];
        for layer in scene.layers.iter().rev() {
            let Some(source) = Source::for_layer(layer) else {
                continue;
            };
            for canvas in CANVASES {
                if self.level(s, layer, canvas).is_none() {
                    continue;
                }
                let base = authored(layer, canvas, elapsed);
                let movement = bank.active.get(&(layer.id, canvas));
                views.push(View {
                    layer: layer.id,
                    canvas,
                    source,
                    overlay: layer.overlay,
                    animated: layer.motion.get(canvas).is_some(),
                    authored: base,
                    current: movement.map_or(base, |m| m.at(elapsed, base)),
                    target: bank.target(layer.id, canvas),
                    remaining_ms: movement.map_or(0, |m| m.remaining(elapsed)),
                });
            }
        }
        Status {
            revision: bank.revision,
            mix_revision: s.levels.revision,
            pending: s.levels.pending(),
            views,
            previous: bank.previous.clone(),
            last: bank.last.clone(),
        }
    }

    pub(in crate::scenes) fn placement_undo_levels(s: &State) -> bool {
        s.levels.placement.undo_levels
    }

    pub(crate) fn place_layers(&self, edit: Edit, gate: u64) -> Result<u64, &'static str> {
        self.queue_placement(&mut self.state.lock().unwrap(), edit, gate)
    }

    fn queue_placement(&self, s: &mut State, edit: Edit, gate: u64) -> Result<u64, &'static str> {
        if !valid(&edit.changes, edit.duration_ms)
            || (!edit.levels.is_empty() && !super::valid_batch(&edit.levels, edit.duration_ms))
        {
            return Err("invalid placement");
        }
        if !Self::can_adjust(s, edit.version, edit.gate, Some(gate))
            || s.levels.pending()
            || s.levels.revision != edit.mix_revision
            || s.levels.placement.revision != edit.revision
        {
            return Err(CHANGED);
        }
        let scene = &s.active.as_ref().ok_or(CHANGED)?.0;
        for change in &edit.changes {
            let layer = scene
                .layers
                .iter()
                .find(|l| l.id == change.layer)
                .ok_or(CHANGED)?;
            if Source::for_layer(layer).is_none()
                || self.level(s, layer, change.canvas).is_none()
                || s.levels.placement.target(change.layer, change.canvas) == change.goal
            {
                return Err(CHANGED);
            }
        }
        // Validate both parts and reserve both revisions under the same
        // lock. No rejected command can consume either revision.
        let revision = edit.revision.checked_add(1).ok_or(CHANGED)?;
        if !edit.levels.is_empty() {
            self.validate_levels(s, &edit.levels)?;
            s.levels.revision = edit.mix_revision.checked_add(1).ok_or(CHANGED)?;
        }
        let bank = &mut s.levels.placement;
        bank.revision = revision;
        bank.queued = Some(edit);
        Ok(bank.revision)
    }

    pub(super) fn apply_placement(
        s: &mut State,
        current: &mut Prepared,
        sample: u64,
        gate: Option<u64>,
        edit: Edit,
    ) -> (Event, Option<super::Event>) {
        let linked = !edit.levels.is_empty();
        let eligible = Self::can_adjust(s, edit.version, edit.gate, gate)
            && edit.mix_revision.checked_add(u64::from(linked)) == Some(s.levels.revision)
            && edit
                .levels
                .iter()
                .all(|change| current.scene.layers.iter().any(|l| l.id == change.layer));
        let elapsed = sample.saturating_sub(s.scene_start);
        let bank = &mut s.levels.placement;
        // Resolve every start pose before touching either compositor. An
        // interrupted movement starts from its interpolated pose on this frame.
        let starts: Option<Vec<_>> = edit
            .changes
            .iter()
            .map(|change| {
                let layer = current.scene.layers.iter().find(|l| l.id == change.layer)?;
                Some(bank.current(layer, change.canvas, elapsed))
            })
            .collect();
        let applied = eligible && starts.is_some();
        if let Some(starts) = starts.filter(|_| eligible) {
            bank.undo_levels = linked;
            bank.previous.clear();
            for (&change, start) in edit.changes.iter().zip(starts) {
                let goal = bank.target(change.layer, change.canvas);
                bank.previous.push(Change { goal, ..change });
                let movement = Move::new(start, change.goal, elapsed, edit.duration_ms);
                bank.active.insert((change.layer, change.canvas), movement);
                match change.canvas {
                    Canvas::Landscape => &mut current.wide,
                    Canvas::Portrait => &mut current.tall,
                }
                .place_layer(change.layer, movement);
            }
        }
        let event = Event {
            version: edit.version,
            revision: bank.revision,
            sample_48k: sample,
            applied,
            duration_ms: edit.duration_ms,
            changes: edit.changes,
        };
        bank.last = Some(event.clone());
        let levels = linked.then(|| {
            Self::apply_levels(
                s,
                current,
                sample,
                super::Edit {
                    version: edit.version,
                    gate: edit.gate,
                    revision: edit.mix_revision,
                    fade_ms: edit.duration_ms,
                    changes: edit.levels,
                },
                applied,
            )
        });
        (event, levels)
    }
}

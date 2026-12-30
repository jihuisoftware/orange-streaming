//! Four shots scoped to one programme visit. Only the worker captures a
//! shot. Desks send an index and revision guard, never arbitrary poses.
use super::{Change, Edit, Goal, MAX_MS, Status};
use crate::{canvas::Canvas, scene::live_layers};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SLOTS: usize = 4;
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bank {
    pub revision: u64,
    pub slots: [Option<Shot>; SLOTS],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pose {
    layer: u32,
    canvas: Canvas,
    goal: Goal,
    strength: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shot(Vec<Pose>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Save,
    Replace,
    Clear,
    Recall { duration_ms: u16 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u64,
    pub gate: u64,
    pub revision: u64,
    pub mix_revision: u64,
    pub memory_revision: u64,
    pub slot: u8,
    pub operation: Action,
}

impl Shot {
    /// Save destinations, not the sampled rectangle or the current point
    /// on a fade. Authored motion must still follow its own clock on return.
    pub fn capture(status: &Status, mix: &live_layers::Status) -> Option<Self> {
        if status.pending
            || mix.pending
            || status.mix_revision != mix.revision
            || status.views.is_empty()
            || !status.valid()
        {
            return None;
        }
        let mut poses = Vec::with_capacity(status.views.len());
        for v in &status.views {
            let row = mix.rows.iter().find(|r| r.layer == v.layer)?;
            let strength = row.level(v.canvas)?.target;
            if strength > 100 || row.source != v.source || row.overlay != v.overlay {
                return None;
            }
            poses.push(Pose {
                layer: v.layer,
                canvas: v.canvas,
                goal: v.target,
                strength,
            });
        }
        Some(Self(poses))
    }

    /// Shared by the confirmation diagram and the worker. A partial
    /// match is never a reason to restore only some of the views.
    pub fn recall(&self, current: &Self, request: Request) -> Option<Edit> {
        let Action::Recall { duration_ms } = request.operation else {
            return None;
        };
        if duration_ms > MAX_MS || self.0.len() != current.0.len() {
            return None;
        }
        let mut changes = vec![];
        let mut levels = BTreeMap::<u32, live_layers::Change>::new();
        for (
            &Pose {
                layer,
                canvas,
                goal,
                strength,
            },
            now,
        ) in self.0.iter().zip(&current.0)
        {
            if (layer, canvas) != (now.layer, now.canvas) || !goal.valid() || strength > 100 {
                return None;
            }
            if goal != now.goal {
                changes.push(Change {
                    layer,
                    canvas,
                    goal,
                });
            }
            if strength != now.strength {
                levels
                    .entry(layer)
                    .or_insert_with(|| live_layers::Change {
                        layer,
                        ..Default::default()
                    })
                    .set(canvas, strength);
            }
        }
        if changes.is_empty() && levels.is_empty() {
            return None;
        }
        Some(Edit {
            version: request.version,
            gate: request.gate,
            revision: request.revision,
            mix_revision: request.mix_revision,
            duration_ms,
            changes,
            levels: levels.into_values().collect(),
        })
    }
}

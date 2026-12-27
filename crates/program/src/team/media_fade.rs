//! Only the common public media gain is exposed to a scheduled show.
//! Recording, monitor, devices and speech have no fields in this protocol.
use super::SceneControl;
#[cfg(test)]
mod tests;
use crate::mix::media_fade::{self, FULL, MAX_MS};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub scene_revision: u64,
    pub revision: u64,
    pub target: u8,
    pub fade_ms: u16,
}
impl Edit {
    pub fn valid(self) -> bool {
        self.revision < u64::MAX && self.target <= 100 && self.fade_ms <= MAX_MS
    }
    pub fn valid_return(self) -> bool {
        self.valid() && self.scene_revision < u64::MAX && (self.target != 0 || self.fade_ms == 0)
    }
    pub fn local(self) -> media_fade::Edit {
        media_fade::Edit {
            revision: self.revision,
            gate: self.scene_revision,
            fade_ms: self.fade_ms,
            targets: media_fade::Targets {
                stream: Some(self.target),
                ..Default::default()
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub id: i64,
    pub edit: Edit,
    pub sample_48k: u64,
    /// None if an intervening cover or expiry prevented application.
    pub from: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reading {
    pub scene_revision: u64,
    pub revision: u64,
    pub through_48k: u64,
    pub current: u32,
    pub target: u32,
    pub remaining_ms: u16,
    pub pending: bool,
    pub last: Option<Receipt>,
}
impl Reading {
    pub fn valid(self) -> bool {
        self.through_48k > 0
            && self.current <= FULL
            && self.target <= FULL
            && self.remaining_ms <= MAX_MS
            && (self.remaining_ms > 0 || self.current == self.target)
            && self.last.is_none_or(|r| {
                r.id > 0
                    && r.edit.valid()
                    && r.sample_48k < self.through_48k
                    && r.edit.scene_revision <= self.scene_revision
                    && r.from
                        .is_none_or(|v| v <= FULL && r.edit.revision < self.revision)
            })
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub reading: Reading,
    pub fresh: bool,
    pub pending: bool,
}
impl Status {
    pub fn allows(&self, control: SceneControl, edit: Edit) -> bool {
        let r = self.reading;
        self.matches(control, edit)
            && !control.backup
            && (r.remaining_ms > 0 || r.current != u32::from(edit.target) * (FULL / 100))
    }
    pub fn allows_return(&self, control: SceneControl, edit: Edit) -> bool {
        control.backup
            && self.matches(control, edit)
            && self.reading.remaining_ms == 0
            && edit.valid_return()
    }
    fn matches(&self, control: SceneControl, edit: Edit) -> bool {
        let r = self.reading;
        self.fresh
            && !self.pending
            && !r.pending
            && r.valid()
            && edit.valid()
            && !control.pending
            && control.blocked_by.is_none()
            && control.revision == edit.scene_revision
            && control.revision == r.scene_revision
            && control.sample_48k.is_some_and(|at| at < r.through_48k)
            && edit.revision == r.revision
    }
}

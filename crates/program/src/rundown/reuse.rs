//! Reusable speech content. Only the spoken text, segment kinds and timed
//! gestures can cross the boundary between a frozen show and a new draft.
use super::{Rundown, Segment};
use crate::gesture::script::{Mark, valid};
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Script {
    pub opening: String,
    pub opening_gestures: Vec<Mark>,
    pub items: Vec<Segment>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Selection {
    pub opening: bool,
    pub checked: Vec<bool>,
    pub append: bool,
}

impl Script {
    pub fn capture(opening: &str, sheet: &Rundown) -> Self {
        Self {
            opening: opening.into(),
            opening_gestures: sheet.opening_gestures.clone(),
            items: sheet.items.clone(),
        }
    }

    pub fn matches(&self, opening: &str, sheet: &Rundown) -> bool {
        self.opening == opening
            && self.opening_gestures == sheet.opening_gestures
            && self.items == sheet.items
    }

    pub fn valid_source(&self) -> bool {
        (!self.items.is_empty() || !self.opening.trim().is_empty())
            && self.opening.chars().count() <= 2000
            && valid(&self.opening_gestures)
            && Rundown::validate_items(&self.items, true).is_ok()
    }

    pub fn select_all(&self) -> Selection {
        Selection {
            opening: !self.opening.trim().is_empty(),
            checked: vec![true; self.items.len()],
            append: false,
        }
    }

    /// Prepare the whole proposed change before touching the draft. Selecting
    /// only an opening must never erase a list, even in replacement mode.
    pub fn prepare(&self, current: &Self, pick: &Selection) -> Result<Self, String> {
        if !self.valid_source()
            || pick.checked.len() != self.items.len()
            || (pick.opening && self.opening.trim().is_empty())
        {
            return Err("节目版本无效，请重新选择".into());
        }
        let any = pick.checked.iter().any(|&v| v);
        if !any && !pick.opening {
            return Err("请勾选开场词或至少一个段落".into());
        }
        let mut next = current.clone();
        if pick.opening {
            next.opening.clone_from(&self.opening);
            next.opening_gestures.clone_from(&self.opening_gestures);
        }
        if any {
            if !pick.append {
                next.items.clear();
            }
            next.items.extend(
                self.items
                    .iter()
                    .zip(&pick.checked)
                    .filter(|(_, enabled)| **enabled)
                    .map(|(item, _)| item.clone()),
            );
        }
        // Existing drafts can have unfinished lines.
        Rundown::validate_items(&next.items, false)?;
        if next == *current {
            return Err("所选内容与当前草稿相同".into());
        }
        Ok(next)
    }

    pub fn install(self, opening: &mut String, sheet: &mut Rundown) {
        *opening = self.opening;
        sheet.opening_gestures = self.opening_gestures;
        sheet.items = self.items;
    }
}

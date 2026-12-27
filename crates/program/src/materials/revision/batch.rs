use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Same,
    New,
    Update,
    Conflict,
}

pub struct Row {
    pub change: Change,
    pub current: Option<usize>,
    pub incoming: Card,
    pub tracked: bool,
    pub matches: Vec<usize>,
    pub ambiguous: bool,
    pub segment_changed: bool,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    #[default]
    Skip,
    Draft,
    Approve,
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub choice: Choice,
    pub conflict_checked: bool,
    pub replace: BTreeSet<usize>,
    pub append: bool,
}
impl Decision {
    pub fn choose(&mut self, choice: Choice) {
        self.choice = choice;
        if choice != Choice::Approve {
            self.replace.clear();
            self.append = false;
        }
    }
}

pub struct Batch {
    before: Rundown,
    rows: Vec<Row>,
    pub absent: usize,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    pub added: usize,
    pub updated: usize,
    pub approved: usize,
    pub returned_to_draft: usize,
    pub replaced: usize,
    pub appended: usize,
    pub retained_copies: usize,
    pub first: Option<usize>,
}

pub struct Applied {
    before: Rundown,
    after: Rundown,
    pub summary: Summary,
}

impl Applied {
    pub fn can_undo(&self, current: &Rundown) -> bool {
        current == &self.after
    }
    pub fn undo(self, current: &mut Rundown) -> Result<(), String> {
        if !self.can_undo(current) {
            return Err("资料或节目单已修改，无法撤销这次更新".into());
        }
        *current = self.before;
        Ok(())
    }
}

const STALE: &str = "资料或节目单已变化，请重新读取 CSV 核对";

impl Batch {
    pub fn open(sheet: &Rundown, bytes: &[u8]) -> Result<Self, String> {
        sheet.validate(false)?;
        let cards = &sheet.materials.cards;
        let mut absent = cards.len();
        let mut rows = Vec::new();
        for (incoming, baseline) in read(bytes)? {
            let code = incoming.code.to_lowercase();
            let current = cards.iter().position(|c| c.code.to_lowercase() == code);
            if current.is_some() {
                absent -= 1;
            }
            let old = current.map(|i| &cards[i]);
            let same = old.is_some_and(|c| {
                c == &Card {
                    approved: c.approved,
                    ..incoming.clone()
                }
            });
            let conflict = baseline
                .as_ref()
                .is_some_and(|v| old.is_none_or(|c| stamp(c) != *v));
            let change = if same {
                Change::Same
            } else if conflict {
                Change::Conflict
            } else if current.is_some() {
                Change::Update
            } else {
                Change::New
            };
            let mut matches = Vec::new();
            let mut ambiguous = false;
            // A copied segment has no persistent source link. Offer only
            // exact, unique candidates, and always require operator opt-in.
            if change != Change::Same
                && let Some(segment) = old.and_then(Card::segment)
            {
                matches = sheet
                    .items
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| {
                        (s.kind == segment.kind
                            && s.title == segment.title
                            && s.text == segment.text)
                            .then_some(i)
                    })
                    .collect();
                ambiguous = !matches.is_empty()
                    && cards
                        .iter()
                        .enumerate()
                        .any(|(i, c)| Some(i) != current && c.segment().as_ref() == Some(&segment));
            }
            let segment_changed = old.is_none_or(|c| {
                c.kind != incoming.kind || c.title != incoming.title || c.script != incoming.script
            });
            rows.push(Row {
                segment_changed,
                change,
                current,
                incoming,
                tracked: baseline.is_some(),
                matches,
                ambiguous,
            });
        }
        if rows.is_empty() {
            return Err("CSV 中没有资料行".into());
        }
        Ok(Self {
            before: sheet.clone(),
            rows,
            absent,
        })
    }
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    pub fn current(&self, sheet: &Rundown) -> bool {
        sheet == &self.before
    }

    fn build(&self, sheet: &Rundown, choices: &[Decision]) -> Result<(Rundown, Summary), String> {
        if !self.current(sheet) || choices.len() != self.rows.len() {
            return Err(STALE.into());
        }
        let mut next = sheet.clone();
        let mut summary = Summary::default();
        let mut written = BTreeSet::new();
        for (row, decision) in self.rows.iter().zip(choices) {
            if decision.choice == Choice::Skip {
                continue;
            }
            if row.change == Change::Same {
                return Err("相同资料无需更新".into());
            }
            let code = &row.incoming.code;
            if row.change == Change::Conflict && !decision.conflict_checked {
                return Err(format!("请先核对 {code} 的版本冲突"));
            }
            let mut card = row.incoming.clone();
            card.approved = decision.choice == Choice::Approve;
            if card.approved {
                summary.approved += 1;
            }
            if decision.append || !decision.replace.is_empty() {
                let segment = card
                    .segment()
                    .ok_or_else(|| format!("请先核对 {code} 并确认有可用话术"))?;
                if decision.append {
                    if !row.matches.is_empty() {
                        return Err("已有匹配段落，请逐段核对".into());
                    }
                    next.items.push(segment.clone());
                    summary.appended += 1;
                }
                for &i in &decision.replace {
                    if row.ambiguous
                        || !row.segment_changed
                        || !row.matches.contains(&i)
                        || !written.insert(i)
                    {
                        return Err(format!("无法确认 {code} 对应的节目段落"));
                    }
                    // Timed gestures belong to the operator's segment.
                    let gestures = std::mem::take(&mut next.items[i].gestures);
                    next.items[i] = Segment {
                        gestures,
                        ..segment.clone()
                    };
                    summary.replaced += 1;
                }
            }
            summary.retained_copies += row.matches.len() - decision.replace.len();
            if let Some(i) = row.current {
                if next.materials.cards[i].approved && !card.approved {
                    summary.returned_to_draft += 1;
                }
                next.materials.cards[i] = card;
                summary.first.get_or_insert(i);
                summary.updated += 1;
            } else {
                summary.first.get_or_insert(next.materials.cards.len());
                next.materials.cards.push(card);
                summary.added += 1;
            }
        }
        next.validate(false)?;
        Ok((next, summary))
    }
    pub fn preview(&self, sheet: &Rundown, choices: &[Decision]) -> Result<Summary, String> {
        self.build(sheet, choices).map(|(_, summary)| summary)
    }
    pub fn apply(&self, sheet: &mut Rundown, choices: &[Decision]) -> Result<Applied, String> {
        let (next, summary) = self.build(sheet, choices)?;
        if summary.first.is_none() {
            return Err("请先选择要应用的资料".into());
        }
        let before = std::mem::replace(sheet, next);
        Ok(Applied {
            before,
            after: sheet.clone(),
            summary,
        })
    }
}

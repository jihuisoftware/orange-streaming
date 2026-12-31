//! One reviewed poll graphic. The worker receives the operator's choices,
//! output references and optional final counts, never the ballots.
use super::{Accent, Origin, Position, Spec};
use serde::{Deserialize, Serialize};

pub const MAX_CHOICES: usize = 4;
pub const MAX_VOTERS: u32 = 4096;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Next {
    Runoff,
    Repeat,
}
impl Next {
    pub fn label(self) -> &'static str {
        match self {
            Self::Runoff => "加赛",
            Self::Repeat => "重投",
        }
    }
}

/// Position in this round maps to the one-based number in the first round.
/// No scene IDs, viewer identities or earlier ballots cross the process boundary.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Continuation {
    pub kind: Next,
    pub round: u16,
    pub originals: Vec<u8>,
}

impl Continuation {
    fn valid(&self, choices: u8) -> bool {
        self.round >= 2
            && self.originals.len() == usize::from(choices)
            && self
                .originals
                .iter()
                .all(|&n| (1..=MAX_CHOICES as u8).contains(&n))
            && self.originals.windows(2).all(|pair| pair[0] < pair[1])
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub question: String,
    pub choices: Vec<String>,
    /// Empty only for a local rehearsal without any destinations.
    pub sources: Vec<Origin>,
    pub seconds: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<Continuation>,
    pub counts: Option<Vec<u32>>,
}

/// Only this aggregate can enter status or session history.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Summary {
    pub inputs: u8,
    pub choices: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<Continuation>,
    pub counts: Option<Vec<u32>>,
}

impl Summary {
    pub fn valid(&self) -> bool {
        (2..=MAX_CHOICES).contains(&usize::from(self.choices))
            && self.inputs <= 16
            && self
                .continuation
                .as_ref()
                .is_none_or(|v| v.valid(self.choices))
            && self.counts.as_ref().is_none_or(|counts| {
                counts.len() == usize::from(self.choices)
                    && counts.iter().copied().map(u64::from).sum::<u64>()
                        <= u64::from(MAX_VOTERS) * u64::from(self.inputs.max(1))
            })
    }

    pub fn label(&self) -> Option<String> {
        if !self.valid() {
            return None;
        }
        let mode = if self.inputs == 0 {
            "模拟投票".to_owned()
        } else {
            format!("观众投票 · {} 路", self.inputs)
        };
        let mode = if let Some(c) = &self.continuation {
            let order = c
                .originals
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join("/");
            format!(
                "{mode} · 第 {} 轮{} · 原编号 {order}",
                c.round,
                c.kind.label()
            )
        } else {
            mode
        };
        Some(if let Some(numbers) = &self.counts {
            let result = numbers
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(" / ");
            format!("{mode} · 票数 {result}")
        } else {
            format!("{mode} · {} 项", self.choices)
        })
    }
}

impl Board {
    pub fn original_index(&self, i: usize) -> Option<usize> {
        self.choices.get(i)?;
        match &self.continuation {
            None => Some(i),
            Some(c) => usize::from(*c.originals.get(i)?)
                .checked_sub(1)
                .filter(|&n| n < MAX_CHOICES),
        }
    }

    pub fn next(&self, totals: &[u32], kind: Next) -> Result<Self, &'static str> {
        const INVALID: &str = "请先核对上一轮投票";
        if self.counts.is_some()
            || totals.len() != self.choices.len()
            || self.choices.len() > MAX_CHOICES
        {
            return Err(INVALID);
        }
        self.graphic()?;
        let mut summary = self.summary();
        summary.counts = Some(totals.to_vec());
        if !summary.valid() {
            return Err(INVALID);
        }
        let top = totals.iter().copied().max().unwrap_or_default();
        let mut choices = Vec::new();
        let mut originals = Vec::new();
        for (i, label) in self.choices.iter().enumerate() {
            if kind == Next::Repeat || (top > 0 && totals[i] == top) {
                choices.push(label.clone());
                originals.push((self.original_index(i).ok_or(INVALID)? + 1) as u8);
            }
        }
        if choices.len() < 2 {
            return Err("需要至少两项有票且并列第一才能加赛");
        }
        let round = self
            .continuation
            .as_ref()
            .map_or(1, |c| c.round)
            .checked_add(1)
            .ok_or("轮次已达上限，请重新创建投票")?;
        let board = Self {
            choices,
            continuation: Some(Continuation {
                kind,
                round,
                originals,
            }),
            ..self.clone()
        };
        board.graphic()?;
        Ok(board)
    }

    pub fn summary(&self) -> Summary {
        Summary {
            inputs: self.sources.len().try_into().unwrap_or(u8::MAX),
            choices: self.choices.len().try_into().unwrap_or(u8::MAX),
            counts: self.counts.clone(),
            continuation: self.continuation.clone(),
        }
    }

    pub fn graphic(&self) -> Result<Spec, &'static str> {
        if !self.summary().valid()
            || self.sources.iter().enumerate().any(|(i, s)| {
                !s.valid() || self.sources[..i].iter().any(|old| old.target == s.target)
            })
        {
            return Err("请核对投票选项、票数和评论来源");
        }
        if self.question.trim().is_empty() || self.question != self.question.trim() {
            return Err("请填写投票问题");
        }
        if !(10..=120).contains(&self.seconds) {
            return Err("投票时长应为 10 至 120 秒");
        }
        let mut fields = Vec::new();
        for (i, choice) in self.choices.iter().enumerate() {
            if choice.is_empty()
                || choice != choice.trim()
                || choice.chars().count() > 6
                || self.choices[..i]
                    .iter()
                    .any(|old| old.to_lowercase() == choice.to_lowercase())
            {
                return Err("选项请填 1 至 6 字，不能重复");
            }
            fields.push(if let Some(totals) = &self.counts {
                format!("{}·{}票", choice, totals[i])
            } else {
                format!("{} {}", i + 1, choice)
            });
        }
        let (prefix, accent, position) = match (self.sources.is_empty(), self.counts.is_some()) {
            (false, false) => ("评论发数字投票", Accent::Orange, Position::Lower),
            (false, true) => ("投票结果", Accent::Jade, Position::Upper),
            (true, false) => ("模拟投票", Accent::Orange, Position::Lower),
            (true, true) => ("模拟结果", Accent::Jade, Position::Upper),
        };
        let prefix = match &self.continuation {
            Some(c) => match (self.sources.is_empty(), self.counts.is_some()) {
                (false, false) => format!("{}·发编号", c.kind.label()),
                (false, true) => format!("{}结果", c.kind.label()),
                (true, false) => format!("模拟{}", c.kind.label()),
                (true, true) => format!("模拟{}结果", c.kind.label()),
            },
            None => prefix.to_owned(),
        };
        let spec = Spec {
            title: self.question.clone(),
            text: format!("{prefix}  {}", fields.join("  ")),
            scroll: None,
            seconds: self.seconds,
            accent,
            position,
        };
        spec.validate(None)?;
        Ok(spec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Board {
        Board {
            question: "下一站去哪里？".into(),
            choices: ["花店", "广场", "兔子家", "草地"].map(String::from).into(),
            sources: vec![Origin {
                target: 1,
                connection: 5,
            }],
            seconds: 30,
            continuation: None,
            counts: None,
        }
    }

    #[test]
    fn repeated_runoffs_keep_first_round_indices_and_discard_all_counts() {
        let original = fixture();
        let next = original.next(&[0, 3, 3, 3], Next::Runoff).unwrap();
        assert_eq!(next.choices, ["广场", "兔子家", "草地"]);
        assert_eq!(next.sources, original.sources);
        assert_eq!(next.seconds, 30);
        assert!(next.counts.is_none());
        let mut last = next.next(&[1, 0, 1], Next::Runoff).unwrap();
        assert_eq!(last.choices, ["广场", "草地"]);
        assert_eq!(last.original_index(0), Some(1));
        assert_eq!(last.original_index(1), Some(3));
        assert_eq!(last.original_index(2), None);
        let info = last.continuation.as_ref().unwrap();
        assert_eq!((info.round, info.originals.as_slice()), (3, &[2, 4][..]));
        assert!(last.graphic().unwrap().text.contains("1 广场  2 草地"));
        let repeat = last.next(&[0, 0], Next::Repeat).unwrap();
        assert_eq!(repeat.continuation.unwrap().originals, [2, 4]);
        last.counts = Some(vec![1, 2]);
        let label = last.summary().label().unwrap();
        assert!(label.contains("原编号 2/4") && label.contains("票数 1 / 2"));
        assert!(!label.contains("草地"));
        assert!(last.next(&[1, 1], Next::Runoff).is_err());
        assert!(
            serde_json::to_value(&original)
                .unwrap()
                .get("continuation")
                .is_none()
        );
    }

    #[test]
    fn followups_reject_ambiguous_maps_overflows_and_false_ties() {
        let mut b = fixture();
        for counts in [
            &[0, 0, 0, 0][..],
            &[1, 2, 1, 1],
            &[1, 1],
            &[MAX_VOTERS, MAX_VOTERS, 0, 0],
        ] {
            assert!(b.next(counts, Next::Runoff).is_err());
        }
        b.sources.clear();
        let mut next = b.next(&[2, 0, 2, 0], Next::Runoff).unwrap();
        assert!(next.graphic().unwrap().text.starts_with("模拟加赛"));
        for ids in [vec![1], vec![1, 1], vec![1, 5], vec![3, 2], vec![0, 2]] {
            next.continuation.as_mut().unwrap().originals = ids;
            assert!(next.graphic().is_err() && next.summary().label().is_none());
        }
        next.continuation.as_mut().unwrap().originals = vec![1, 3];
        next.continuation.as_mut().unwrap().round = u16::MAX;
        assert!(next.next(&[0, 0], Next::Repeat).is_err());
        next.continuation.as_mut().unwrap().round = 1;
        assert!(next.graphic().is_err());
    }

    #[test]
    fn keep_the_trial_label_and_publish_only_bounded_aggregates() {
        let mut b = fixture();
        assert!(b.graphic().unwrap().text.contains("4 草地"));
        assert!(
            !serde_json::to_string(&b.summary())
                .unwrap()
                .contains("花店")
        );
        b.sources.clear();
        assert!(b.graphic().unwrap().text.starts_with("模拟投票"));
        b.counts = Some(vec![4, 1, 0, 5]);
        assert!(b.graphic().unwrap().text.starts_with("模拟结果"));
        assert_eq!(
            b.summary().label().unwrap(),
            "模拟投票 · 票数 4 / 1 / 0 / 5"
        );
        for invalid in [vec![0], vec![MAX_VOTERS, 0, 0, 1], vec![u32::MAX; 4]] {
            b.counts = Some(invalid);
            assert!(b.graphic().is_err());
            assert!(b.summary().label().is_none());
        }
    }

    #[test]
    fn repeated_sources_ambiguous_choices_and_invisible_text_are_rejected() {
        let mut b = fixture();
        b.sources.push(Origin {
            target: 1,
            connection: 7,
        });
        assert!(b.graphic().is_err());
        b.sources.pop();
        for label in ["花店", "", " too", "1234567", "a\u{202e}B"] {
            b.choices[1] = label.into();
            assert!(b.graphic().is_err());
        }
        b.choices = vec!["x".into(), "X".into()];
        assert!(b.graphic().is_err());
        b.choices.pop();
        assert!(b.graphic().is_err());
    }
}

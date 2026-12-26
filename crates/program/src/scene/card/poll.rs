//! One reviewed poll graphic. The worker receives the operator's choices,
//! output references and optional final counts, never the ballots.
use super::{Accent, Origin, Position, Spec};
use serde::{Deserialize, Serialize};

pub const MAX_CHOICES: usize = 4;
pub const MAX_VOTERS: u32 = 4096;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub question: String,
    pub choices: Vec<String>,
    /// Empty only for a local rehearsal without any destinations.
    pub sources: Vec<Origin>,
    pub seconds: u16,
    pub counts: Option<Vec<u32>>,
}

/// Only this aggregate can enter status or session history.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Summary {
    pub inputs: u8,
    pub choices: u8,
    pub counts: Option<Vec<u32>>,
}

impl Summary {
    pub fn valid(&self) -> bool {
        (2..=MAX_CHOICES).contains(&usize::from(self.choices))
            && self.inputs <= 16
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
    pub fn summary(&self) -> Summary {
        Summary {
            inputs: self.sources.len().try_into().unwrap_or(u8::MAX),
            choices: self.choices.len().try_into().unwrap_or(u8::MAX),
            counts: self.counts.clone(),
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
        let spec = Spec {
            title: self.question.clone(),
            text: format!("{prefix}  {}", fields.join("  ")),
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
            counts: None,
        }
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

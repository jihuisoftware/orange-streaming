//! The authored layer and its text stay immutable for the duration of a take.
//! Only the authenticated edit contains copy. Events contain metadata only.
use serde::{Deserialize, Serialize};

pub fn valid_text(text: &str) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= 120
        && text.split('\n').count() <= 4
        && !text.chars().any(|c| c.is_control() && c != '\n')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Replace,
    Hide,
    Show,
    Restore,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub version: u64,
    pub gate: u64,
    pub revision: u64,
    pub layer: u32,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub target: Target,
    pub action: Action,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}
impl Edit {
    pub fn valid(&self) -> bool {
        self.target.layer != 0
            && match self.action {
                Action::Replace => self.text.as_deref().is_some_and(valid_text),
                _ => self.text.is_none(),
            }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub version: u64,
    pub revision: u64,
    pub layer: u32,
    pub action: Action,
    pub applied: bool,
    pub sample_48k: u64,
}
impl Event {
    pub fn valid(self) -> bool {
        self.revision > 0 && self.layer > 0
    }
    pub fn description(self) -> String {
        let action = match self.action {
            Action::Replace => "替换文字",
            Action::Hide => "隐藏文字",
            Action::Show => "显示或重播文字",
            Action::Restore => "恢复原文",
        };
        let result = if self.applied {
            "已应用"
        } else {
            "已取消"
        };
        format!(
            "场景版本 {} · 图层 #{} · {} · {} · {:.3} 秒",
            self.version,
            self.layer,
            action,
            result,
            self.sample_48k as f64 / 48_000.
        )
    }
}

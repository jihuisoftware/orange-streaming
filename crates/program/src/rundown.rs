//! Versioned, serializable content shared by room drafts, frozen broadcasts and the playout engine.
use serde::{Deserialize, Serialize};

pub mod reuse;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AfterInsert {
    #[default]
    Continue,
    Next,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Opening,
    #[default]
    Narration,
    Product,
    Interaction,
    Closing,
}
impl Kind {
    pub const ALL: [Self; 5] = [
        Self::Opening,
        Self::Narration,
        Self::Product,
        Self::Interaction,
        Self::Closing,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Opening => "开场",
            Self::Narration => "讲解",
            Self::Product => "商品",
            Self::Interaction => "互动",
            Self::Closing => "收尾",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gestures: Vec<crate::gesture::script::Mark>,
    pub title: String,
    pub text: String,
    #[serde(default)]
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rundown {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub opening_gestures: Vec<crate::gesture::script::Mark>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub presenters: std::collections::BTreeMap<String, crate::presenter::Presenter>,
    pub show_captions: bool,
    #[serde(skip_serializing_if = "crate::captions::Layout::is_default")]
    pub caption_layout: crate::captions::Layout,
    pub review_answers: bool,
    pub materials: crate::materials::Catalog,
    pub items: Vec<Segment>,
    pub looping: bool,
    pub after_insert: AfterInsert,
    pub insert_wait_secs: u16,
}
impl Default for Rundown {
    fn default() -> Self {
        Self {
            opening_gestures: Vec::new(),
            presenters: Default::default(),
            show_captions: false,
            caption_layout: Default::default(),
            review_answers: false,
            materials: Default::default(),
            items: vec![],
            looping: false,
            after_insert: AfterInsert::Continue,
            insert_wait_secs: 60,
        }
    }
}
impl Rundown {
    pub fn scripted(&self, opening: &str) -> bool {
        !self.items.is_empty() || (!self.opening_gestures.is_empty() && !opening.trim().is_empty())
    }
    pub fn freeze(&mut self, actor_digest: Option<&str>) {
        self.materials.cards.retain(|card| card.approved);
        if let Some(key) = actor_digest {
            self.presenters.retain(|digest, _| digest == key);
        }
    }
    pub const MAX: usize = 64;
    pub fn validate(&self, ready: bool) -> Result<(), String> {
        self.materials.validate()?;
        self.caption_layout.validate()?;
        if !crate::gesture::script::valid(&self.opening_gestures) {
            return Err("请检查开场词的形象动作时间和数量".into());
        }
        if self.presenters.len() > 32 {
            return Err("每间房最多保存 32 个角色版本的主持设置".into());
        }
        for (digest, profile) in &self.presenters {
            if digest.len() != 64
                || !digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            {
                return Err("主持设置需要有效的角色版本摘要".into());
            }
            profile.validate()?;
        }
        if !(5..=180).contains(&self.insert_wait_secs) {
            return Err("插播等待上限应为 5 至 180 秒".into());
        }
        Self::validate_items(&self.items, ready)
    }
    fn validate_items(items: &[Segment], ready: bool) -> Result<(), String> {
        if items.len() > Self::MAX {
            return Err("一个节目单最多 64 段".into());
        }
        let mut size = 0;
        for (i, s) in items.iter().enumerate() {
            if !crate::gesture::script::valid(&s.gestures) {
                return Err(format!("请检查第 {} 段的形象动作时间和数量", i + 1));
            }
            if s.title.chars().count() > 80 || s.text.chars().count() > 2000 {
                return Err(format!("第 {} 段超出标题或台词长度", i + 1));
            }
            if ready && (s.title.trim().is_empty() || s.text.trim().is_empty()) {
                return Err(format!("请补齐第 {} 段的标题和台词", i + 1));
            }
            size += s.title.len() + s.text.len();
        }
        if size > 48 * 1024 {
            return Err("节目单文字超过 48 KiB，请拆分节目".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod presenter_tests {
    use super::*;
    use crate::presenter::Presenter;
    #[test]
    fn only_the_selected_version_enters_the_broadcast() {
        let mut sheet = Rundown::default();
        let duck = "b".repeat(64);
        let fox = "a".repeat(64);
        for (digest, title) in [(&duck, "河岸讲解员"), (&fox, "山林向导")] {
            sheet.presenters.insert(
                digest.clone(),
                Presenter {
                    persona: title.into(),
                    ..Default::default()
                },
            );
        }
        assert!(sheet.validate(true).is_ok());
        let mut published = sheet.clone();
        published.freeze(Some(&fox));
        assert_eq!(published.presenters.len(), 1);
        assert_eq!(published.presenters[&fox].persona, "山林向导");
        assert_eq!(sheet.presenters.len(), 2);
        let speaker = sheet.presenters.get_mut(&duck).unwrap();
        speaker.voice.rate_percent = 0;
        assert!(sheet.validate(true).is_err());
    }
}

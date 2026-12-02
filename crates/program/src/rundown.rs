//! Versioned, serializable content shared by room drafts, frozen broadcasts and the playout engine.
use serde::{Deserialize, Serialize};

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
    pub title: String,
    pub text: String,
    #[serde(default)]
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rundown {
    pub show_captions: bool,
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
            show_captions: false,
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
    pub const MAX: usize = 64;
    pub fn validate(&self, ready: bool) -> Result<(), String> {
        self.materials.validate()?;
        if !(5..=180).contains(&self.insert_wait_secs) {
            return Err("插播等待上限应为 5 至 180 秒".into());
        }
        if self.items.len() > Self::MAX {
            return Err("一个节目单最多 64 段".into());
        }
        let mut size = 0;
        for (i, s) in self.items.iter().enumerate() {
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

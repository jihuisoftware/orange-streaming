use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Canvas {
    #[default]
    Landscape,
    Portrait,
}
impl Canvas {
    pub fn key(self) -> &'static str {
        match self {
            Self::Landscape => "landscape",
            Self::Portrait => "portrait",
        }
    }
    pub fn size(self) -> (u32, u32) {
        match self {
            Self::Landscape => (1280, 720),
            Self::Portrait => (720, 1280),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Landscape => "横屏 16:9",
            Self::Portrait => "竖屏 9:16",
        }
    }
}

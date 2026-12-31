//! An alert is a single observed occurrence. Operator acknowledgement and
//! the outcome of that occurrence are independent facts.
pub mod review;
use serde::{Deserialize, Serialize};
pub const PAGE: usize = 32;
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    #[default]
    Unread,
    Active,
    All,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    LateStart,
    LostNode,
    Delivery,
    NoVideo,
    NoAudio,
    StatusStale,
    BlockedSource,
    Failed,
    Interrupted,
    Missed,
}

impl Kind {
    pub fn has_destination(self) -> bool {
        matches!(self, Self::Delivery | Self::NoVideo | Self::NoAudio)
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    Recovered,
    Replaced,
    Ended,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Entry {
    pub id: i64,
    pub room: i64,
    pub show: i64,
    pub generation: i32,
    pub kind: Kind,
    pub destination: String,
    pub opened_utc: String,
    pub closed_utc: Option<String>,
    pub resolution: Option<Resolution>,
    pub acknowledged_utc: Option<String>,
    pub acknowledged_by: Option<i64>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Page {
    pub team: i64,
    pub member: i64,
    pub role: super::Role,
    pub filter: Filter,
    pub before: Option<i64>,
    pub active: i64,
    pub unread: i64,
    pub fresh: bool,
    pub more: bool,
    pub entries: Vec<Entry>,
}

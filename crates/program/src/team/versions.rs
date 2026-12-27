//! Bookings are immutable sources. The index intentionally omits script text.
use crate::rundown::reuse::Script;
use serde::{Deserialize, Serialize};
pub const PAGE: usize = 20;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub show: i64,
    pub revision: i64,
    pub starts: i64,
    pub title: String,
    pub state: String,
    pub opening: bool,
    pub segments: usize,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub room: i64,
    pub before: Option<i64>,
    pub entries: Vec<Entry>,
    pub more: bool,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edition {
    pub room: i64,
    pub show: i64,
    pub revision: i64,
    pub script: Script,
}

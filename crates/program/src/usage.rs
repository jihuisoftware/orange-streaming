use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub mod audit;

/// Cumulative within a single media-worker generation; one native H.264 access unit is 40 ms.
#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Sample {
    #[serde(default)]
    pub gpu_engine_ms: Option<i64>,
    #[serde(default)]
    pub gpu_sample_ms: i64,
    pub sequence: i64,
    pub programme_frames: i64,
    pub model_calls: i64,
    pub outputs: BTreeMap<String, Output>,
    pub sealed: bool,
}
#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Output {
    pub frames: i64,
    pub bytes: i64,
    pub retries: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    pub programme_fen_hour: i64,
    pub output_fen_hour: i64,
    pub model_fen_call: i64,
    pub budget_fen: i64,
    pub deny_over_budget: bool,
    pub calls_per_show: i64,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            programme_fen_hour: 0,
            output_fen_hour: 0,
            model_fen_call: 0,
            budget_fen: 0,
            deny_over_budget: false,
            calls_per_show: 100,
        }
    }
}
impl Policy {
    pub fn valid(&self) -> bool {
        [
            self.programme_fen_hour,
            self.output_fen_hour,
            self.model_fen_call,
        ]
        .into_iter()
        .all(|v| (0..=1_000_000).contains(&v))
            && (0..=1_000_000_000_000).contains(&self.budget_fen)
            && (0..=100_000).contains(&self.calls_per_show)
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Line {
    #[serde(default)]
    pub rejected: i64,
    pub gpu_engine_ms: Option<i64>,
    pub gpu_sample_ms: i64,
    pub room: i64,
    pub show: i64,
    pub state: String,
    pub coverage: String,
    pub programme_ms: i64,
    pub output_ms: i64,
    pub model_calls: i64,
    pub media_bytes: i64,
    pub retries: i64,
    pub cost_fen: i64,
    pub reserved_fen: i64,
    pub programme_fen_hour: Option<i64>,
    pub output_fen_hour: Option<i64>,
    pub model_fen_call: Option<i64>,
}
#[derive(Debug, Deserialize, Serialize)]
pub struct Report {
    pub totals: Totals,
    pub month: String,
    pub room: Option<i64>,
    pub policy: Policy,
    pub revision: i64,
    pub spent_fen: i64,
    pub committed_fen: i64,
    pub scope_fen: i64,
    pub unknown: i64,
    pub lines: Vec<Line>,
    pub more: bool,
}
#[derive(Debug, Deserialize, Serialize)]
pub struct Totals {
    #[serde(default)]
    pub rejected: i64,
    pub programme_ms: i64,
    pub output_ms: i64,
    pub model_calls: i64,
    pub media_bytes: i64,
    pub retries: i64,
    pub gpu_engine_ms: Option<i64>,
    pub gpu_sample_ms: i64,
}
#[derive(Debug, Deserialize, Serialize)]
pub struct Detail {
    pub node: Option<i64>,
    pub began_utc: Option<String>,
    pub ended_utc: Option<String>,
    pub rejected: Option<i64>,
    pub issue: Option<String>,
    pub generation: i32,
    pub seen_utc: Option<String>,
    pub sample: Option<Sample>,
}

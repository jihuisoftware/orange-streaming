//! Local readiness report. The launch snapshot and its secrets never form part
//! of the response.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pass,
    Warning,
    Failed,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Check {
    pub label: String,
    pub status: Status,
    pub detail: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Report {
    pub checks: Vec<Check>,
}
impl Report {
    pub fn add(&mut self, label: &str, status: Status, detail: impl Into<String>) {
        self.checks.push(Check {
            label: label.into(),
            status,
            detail: detail.into(),
        });
    }
    pub fn failure(&self) -> Option<&str> {
        self.checks
            .iter()
            .find(|c| c.status == Status::Failed)
            .map(|c| c.detail.as_str())
    }
    pub fn ready(&self) -> bool {
        !self.checks.is_empty() && self.failure().is_none()
    }
}

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Receiver {
    PlatformPlayer,
    ControlledReceiver,
}
impl Receiver {
    pub fn label(self) -> &'static str {
        match self {
            Self::PlatformPlayer => "平台观看端",
            Self::ControlledReceiver => "受控接收端",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub request_id: String,
    pub destination: String,
    pub connection: i64,
    pub receiver: Receiver,
    pub picture: bool,
    pub sound: bool,
    pub evidence_sha256: Option<String>,
}
impl Check {
    pub fn valid(&self) -> bool {
        let hex = |v: &str, n| v.len() == n && v.bytes().all(|b| b.is_ascii_hexdigit());
        hex(&self.request_id, 32)
            && self.connection > 0
            && !self.destination.is_empty()
            && self.destination.len() <= 64
            && self
                .destination
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            && self.evidence_sha256.as_ref().is_none_or(|s| hex(s, 64))
    }
    pub fn result(&self) -> &'static str {
        match (self.picture, self.sound) {
            (true, true) => "有画面、有声音",
            (true, false) => "有画面、无声音",
            (false, true) => "无画面、有声音",
            _ => "无画面、无声音",
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Observation {
    pub sequence: i64,
    pub check: Check,
    pub at_utc: String,
    pub member: Option<i64>,
    pub generation: i32,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Delivery {
    #[serde(default)]
    pub source_origin_ms: Option<i64>,
    #[serde(default)]
    pub meter: Option<crate::usage::Output>,
    pub error_kind: Option<String>,
    pub ca_sha256: Option<String>,
    pub destination: String,
    pub connection: i64,
    pub state: String,
    pub transport: String,
    pub platform: crate::output::Platform,
}

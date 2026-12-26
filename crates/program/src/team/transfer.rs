//! Administrator-requested moves between two different logical nodes.
//! The destination never sees a credential or a second copy of the show
//! while it is acknowledging availability.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub show: i64,
    pub generation: i32,
    pub target: i64,
    pub request_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Target {
    pub node: i64,
    pub name: String,
    pub eligible: usize,
    pub with_model: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Options {
    pub show: i64,
    pub generation: i32,
    pub source: String,
    pub targets: Vec<Target>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Waiting,
    Ready,
    Releasing,
    Released,
    Claimed,
    Sending,
    Fallback,
    Cancelled,
    Expired,
    Aborted,
}
impl Phase {
    pub fn cancellable(self) -> bool {
        matches!(self, Self::Waiting | Self::Ready)
    }
    pub fn pending(self) -> bool {
        self.cancellable() || matches!(self, Self::Releasing | Self::Released | Self::Claimed)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Waiting => "等待目标节点确认",
            Self::Ready => "目标已确认，等待原节点交接",
            Self::Releasing => "原节点正在停止发送",
            Self::Released => "原节点已释放，等待接管",
            Self::Claimed => "下一代已接单，等待发送",
            Self::Sending => "目标节点已报告发送",
            Self::Fallback => "其他节点已报告发送",
            Self::Cancelled => "已取消迁移",
            Self::Expired => "目标确认超时",
            Self::Aborted => "迁移未完成，请核对当前场次",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Receipt {
    pub id: i64,
    pub show: i64,
    pub room: i64,
    pub generation: i32,
    pub source: String,
    pub target: String,
    pub target_node: i64,
    pub actual: Option<String>,
    pub phase: Phase,
    pub requested_ms: i64,
    pub release_to_send_ms: Option<i64>,
}

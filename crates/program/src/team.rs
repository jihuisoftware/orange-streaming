use crate::rundown::Rundown;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Admin,
    Operator,
    Viewer,
}
impl Role {
    pub fn key(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Operator => "operator",
            Self::Viewer => "viewer",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Admin => "管理员",
            Self::Operator => "运营",
            Self::Viewer => "只读",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Member {
    pub id: i64,
    pub name: String,
    pub role: Role,
    pub active: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Workspace {
    pub id: i64,
    pub name: String,
    pub member: Member,
    pub rooms: Vec<RoomSummary>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomSummary {
    pub id: i64,
    pub title: String,
    pub revision: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub title: String,
    pub opening: String,
    pub rundown: Rundown,
}
impl Draft {
    pub fn validate(&self) -> bool {
        !self.title.trim().is_empty()
            && self.title.chars().count() <= 120
            && self.opening.chars().count() <= 2000
            && self.rundown.validate(false).is_ok()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Room {
    pub id: i64,
    pub revision: i64,
    pub draft: Draft,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateRoom {
    pub revision: i64,
    pub draft: Draft,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Invite {
    pub name: String,
    pub role: Role,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeMember {
    pub role: Role,
    pub active: bool,
}
#[derive(Deserialize, Serialize)]
pub struct Issued {
    pub id: i64,
    pub token: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Event {
    pub sequence: i64,
    pub at: String,
    pub member: i64,
    pub action: String,
    pub subject: i64,
    pub detail: String,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Workspace,
    Room { id: i64 },
    CreateRoom { request_id: String, draft: Draft },
    UpdateRoom { id: i64, change: UpdateRoom },
    Members,
    Invite { invite: Invite },
    ChangeMember { id: i64, change: ChangeMember },
    Events { after: i64 },
}
impl Action {
    pub fn permission(&self) -> Role {
        match self {
            Self::Workspace | Self::Room { .. } | Self::Events { .. } => Role::Viewer,
            Self::CreateRoom { .. } | Self::UpdateRoom { .. } => Role::Operator,
            Self::Members | Self::Invite { .. } | Self::ChangeMember { .. } => Role::Admin,
        }
    }
    pub fn changes_data(&self) -> bool {
        matches!(
            self,
            Self::CreateRoom { .. }
                | Self::UpdateRoom { .. }
                | Self::Invite { .. }
                | Self::ChangeMember { .. }
        )
    }
}
#[derive(Deserialize, Serialize)]
#[serde(tag = "result", content = "data", rename_all = "snake_case")]
pub enum Reply {
    Workspace(Workspace),
    Room(Room),
    Members(Vec<Member>),
    Issued(Issued),
    Updated,
    Events(Vec<Event>),
}

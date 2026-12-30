pub mod alerts;
pub mod answers;
pub mod maintenance;
pub mod media_fade;
pub mod multiview;
pub mod package_check;
pub mod preflight;
pub mod programme;
pub mod recovery;
pub mod replies;
pub mod retry;
pub mod series;
pub mod shortlist;
pub mod transfer;
pub mod versions;
use crate::rundown::Rundown;
use serde::{Deserialize, Serialize};

/// Maximum validity of one media child grant, measured from the start
/// of its supervisor's database round trip, never from the pipe delivery.
pub const PUBLISH_LEASE_MS: u64 = 6000;

/// Also sizes the server's migration array, so a new migration requires
/// the node package to declare the same database revision.
pub const DATABASE_SCHEMA: usize = 26;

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
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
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
    #[serde(default)]
    pub scene: Option<SceneVersion>,
    #[serde(default)]
    pub backup: Option<SceneVersion>,
    #[serde(default)]
    pub asset: Option<AssetVersion>,
    pub id: i64,
    pub revision: i64,
    pub draft: Draft,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SceneVersion {
    pub digest: String,
    pub name: String,
    pub bytes: i64,
    pub layers: i32,
    pub media_files: i32,
    pub host: Option<String>,
    pub needs_capture: bool,
}
pub const SCENE_MIME: &str = "application/vnd.orange-streaming.scene";
/// One acknowledged part is also the maximum allocation for a retry.
pub const SCENE_PART: usize = 1024 * 1024;
pub const UPLOAD_ID: &str = "x-orange-upload-id";
pub const UPLOAD_SIZE: &str = "x-orange-upload-size";
pub const UPLOAD_OPERATION: &str = "x-orange-upload-operation";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneReceipt {
    pub id: String,
    pub total: u64,
    pub offset: u64,
    pub published: Option<SceneVersion>,
}
pub const SCENE_TRANSFER_LIMIT: u64 = 4 * 1024 * 1024 * 1024 + 12 * 16 * 1024 * 1024 + 65536;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AssetVersion {
    pub digest: String,
    pub asset_id: String,
    pub version: String,
    pub name: String,
    pub attribution: String,
    pub format: String,
    pub bytes: i32,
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
    Alerts {
        #[serde(default)]
        filter: alerts::Filter,
        #[serde(default)]
        before: Option<i64>,
    },
    AcknowledgeAlert {
        id: i64,
    },
    Multiview {
        #[serde(default)]
        after: i64,
        #[serde(default)]
        cursors: Vec<multiview::Cursor>,
    },
    Preview {
        id: i64,
        generation: i32,
        canvas: crate::canvas::Canvas,
        after: Option<i64>,
    },
    Scenes {
        #[serde(default)]
        after: String,
    },
    ChooseScenes {
        id: i64,
        revision: i64,
        scene: Option<String>,
        backup: Option<String>,
    },
    Assets {
        #[serde(default)]
        after: String,
    },
    ChooseAsset {
        id: i64,
        revision: i64,
        digest: Option<String>,
    },
    ViewerCheck {
        id: i64,
        generation: i32,
        check: crate::viewing::Check,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recognition: Option<recovery::Recognition>,
    },
    Audience {
        show: i64,
        generation: i32,
        #[serde(rename = "decision")]
        operation: AudienceOp,
    },
    Console {
        id: i64,
    },
    LiveCue {
        id: i64,
        generation: i32,
        request_id: String,
        cue: LiveCue,
    },
    Usage {
        #[serde(default, skip_serializing_if = "crate::usage::RoomQuery::is_default")]
        comparison: crate::usage::RoomQuery,
        month: String,
        room: Option<i64>,
        #[serde(default)]
        after: i64,
    },
    UsageDetail {
        id: i64,
    },
    SetUsagePolicy {
        revision: i64,
        policy: crate::usage::Policy,
    },
    ProgrammeVersions {
        room: i64,
        before: Option<i64>,
    },
    ProgrammeVersion {
        room: i64,
        show: i64,
    },
    AnswerHistory {
        id: i64,
        generation: i32,
        before: Option<i64>,
    },
    Runs {
        id: i64,
    },
    SetCapacity {
        limit: i32,
        room: i64,
    },
    Calendar {
        room: i64,
    },
    CheckBooking {
        check: preflight::Request,
    },
    TransferOptions {
        id: i64,
        generation: i32,
    },
    TransferShow {
        request: transfer::Request,
    },
    CancelTransfer {
        id: i64,
        generation: i32,
        transfer: i64,
    },
    NodeImpact {
        room: i64,
        node: i64,
        revision: i64,
    },
    SetNodeDrain {
        room: i64,
        node: i64,
        revision: i64,
        drain: bool,
    },
    BrowseCalendar {
        room: i64,
        page: SchedulePage,
    },
    Reschedule {
        id: i64,
        expected: i64,
        start: i64,
    },
    CheckSeries {
        plan: series::Plan,
    },
    BookSeries {
        plan: series::Plan,
        request_id: String,
    },
    Book {
        booking: Booking,
    },
    StopBooking {
        id: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected: Option<i64>,
    },
    Workspace,
    Room {
        id: i64,
    },
    CreateRoom {
        request_id: String,
        draft: Draft,
    },
    UpdateRoom {
        id: i64,
        change: UpdateRoom,
    },
    Members,
    Invite {
        invite: Invite,
    },
    ChangeMember {
        id: i64,
        change: ChangeMember,
    },
    Events {
        after: i64,
    },
}
impl Action {
    pub fn permission(&self) -> Role {
        match self {
            Self::Workspace
            | Self::Alerts { .. }
            | Self::Multiview { .. }
            | Self::Preview { .. }
            | Self::Assets { .. }
            | Self::Scenes { .. }
            | Self::Usage { .. }
            | Self::UsageDetail { .. }
            | Self::Room { .. }
            | Self::Events { .. }
            | Self::Calendar { .. }
            | Self::BrowseCalendar { .. }
            | Self::AnswerHistory { .. }
            | Self::Runs { .. } => Role::Viewer,
            Self::CreateRoom { .. }
            | Self::AcknowledgeAlert { .. }
            | Self::ProgrammeVersions { .. }
            | Self::ProgrammeVersion { .. }
            | Self::CheckBooking { .. }
            | Self::CheckSeries { .. }
            | Self::BookSeries { .. }
            | Self::ChooseAsset { .. }
            | Self::ChooseScenes { .. }
            | Self::Console { .. }
            | Self::LiveCue { .. }
            | Self::ViewerCheck { .. }
            | Self::Audience { .. }
            | Self::UpdateRoom { .. }
            | Self::Book { .. }
            | Self::Reschedule { .. }
            | Self::StopBooking { .. } => Role::Operator,
            Self::SetUsagePolicy { .. }
            | Self::NodeImpact { .. }
            | Self::TransferOptions { .. }
            | Self::TransferShow { .. }
            | Self::CancelTransfer { .. }
            | Self::SetNodeDrain { .. }
            | Self::Members
            | Self::Invite { .. }
            | Self::ChangeMember { .. }
            | Self::SetCapacity { .. } => Role::Admin,
        }
    }
    pub fn changes_data(&self) -> bool {
        matches!(
            self,
            Self::CreateRoom { .. }
                | Self::AcknowledgeAlert { .. }
                | Self::ChooseAsset { .. }
                | Self::ChooseScenes { .. }
                | Self::LiveCue { .. }
                | Self::ViewerCheck { .. }
                | Self::Audience { .. }
                | Self::UpdateRoom { .. }
                | Self::SetUsagePolicy { .. }
                | Self::Invite { .. }
                | Self::ChangeMember { .. }
                | Self::Book { .. }
                | Self::BookSeries { .. }
                | Self::Reschedule { .. }
                | Self::StopBooking { .. }
                | Self::SetCapacity { .. }
                | Self::SetNodeDrain { .. }
                | Self::TransferShow { .. }
                | Self::CancelTransfer { .. }
        )
    }
}
#[derive(Deserialize, Serialize)]
#[serde(tag = "result", content = "data", rename_all = "snake_case")]
pub enum Reply {
    Alerts(alerts::Page),
    AlertAcknowledged {
        id: i64,
    },
    Multiview(multiview::Page),
    Preview(Preview),
    AssetChosen(Room),
    ScenesChosen(Room),
    Scenes {
        versions: Vec<SceneVersion>,
        more: bool,
    },
    Assets {
        versions: Vec<AssetVersion>,
        more: bool,
    },
    CueQueued(Console),
    Console(Console),
    UsagePolicySaved,
    Usage(crate::usage::Report),
    UsageDetail {
        id: i64,
        generations: Vec<crate::usage::Detail>,
    },
    ProgrammeVersions(versions::Page),
    ProgrammeVersion(versions::Edition),
    AnswerHistory(answers::Page),
    Runs {
        id: i64,
        attempts: Vec<Run>,
        #[serde(default)]
        observations: Vec<crate::viewing::Observation>,
    },
    Calendar(Calendar),
    BookingCheck(preflight::Report),
    SeriesCheck(series::Report),
    SeriesBooked(series::Receipt),
    NodeImpact(maintenance::Report),
    TransferOptions(transfer::Options),
    TransferStatus(transfer::Receipt),
    Booking(Show),
    Workspace(Workspace),
    Room(Room),
    Members(Vec<Member>),
    Issued(Issued),
    Updated,
    Events(Vec<Event>),
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LiveCue {
    RetryOutput {
        wait: retry::Wait,
    },
    /// Restore primary video and start the public media gain together.
    ReturnMedia {
        edit: media_fade::Edit,
    },
    MediaFade {
        edit: media_fade::Edit,
    },
    Gesture {
        edit: crate::gesture::Edit,
    },
    Programme {
        expected: u64,
        scene_revision: Option<u64>,
        operation: programme::Operation,
    },
    SwitchScene {
        expected: u64,
        backup: bool,
    },
    Speak {
        text: String,
    },
    Ask {
        model: String,
        question: String,
    },
    Interrupt,
    Review {
        turn: u64,
        text: Option<String>,
    },
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SceneControl {
    #[serde(default)]
    pub blocked_by: Option<crate::scene::capture::Loss>,
    pub revision: u64,
    pub backup: bool,
    pub custom_backup: bool,
    pub pending: bool,
    pub sample_48k: Option<u64>,
    pub elapsed_ms: Option<u64>,
    pub receipt: Option<i64>,
}
#[derive(Serialize, Deserialize)]
pub struct Console {
    #[serde(default)]
    pub media_return: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_fade: Option<media_fade::Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gesture_cue: Option<crate::gesture::script::Receipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gesture: Option<crate::gesture::Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub programme: Option<programme::Programme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<recovery::Summary>,
    #[serde(default)]
    pub video_progress: Vec<crate::output_minutes::video::Video>,
    #[serde(default)]
    pub output_quality: Option<crate::output_minutes::Report>,
    #[serde(default)]
    pub resources: Option<crate::resources::Minute>,
    pub usage_rejected: Option<i64>,
    pub usage_issue: Option<String>,
    #[serde(default)]
    pub scene_control: Option<SceneControl>,
    #[serde(default)]
    pub delivery: Vec<crate::viewing::Delivery>,
    #[serde(default)]
    pub observations: Vec<crate::viewing::Observation>,
    #[serde(default)]
    pub audience: Option<AudienceFeed>,
    pub show: i64,
    pub generation: i32,
    pub remaining_calls: i64,
    pub turn: u64,
    pub state: String,
    pub draft: Option<String>,
    pub requests: Vec<CueRecord>,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AudienceOp {
    WithdrawAnswer {
        comment: i64,
        receipt: i64,
    },
    DraftReply {
        comment: i64,
        replaces: Option<i64>,
        text: String,
    },
    ReviewReply {
        comment: i64,
        draft: i64,
        approve: bool,
    },
    Shortlist {
        comment: i64,
        change: shortlist::Change,
        expected: shortlist::Order,
    },
    Answer {
        comment: i64,
        model: String,
    },
    Dismiss {
        comment: i64,
    },
    Pause,
    Resume,
    Forget,
}
#[derive(Serialize, Deserialize)]
pub struct AudienceFeed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topics: Option<shortlist::topics::Index>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replies: Option<replies::Desk>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortlist: Option<shortlist::Order>,
    pub video: String,
    pub state: String,
    pub reason: String,
    pub last_page_utc: Option<String>,
    pub online: bool,
    pub received: i64,
    pub discarded: i64,
    pub gaps: i32,
    pub pending: Vec<Comment>,
    pub selected: Vec<Selection>,
}
#[derive(Serialize, Deserialize)]
pub struct Comment {
    pub id: i64,
    pub author: String,
    pub body: String,
    pub posted_utc: String,
}
#[derive(Serialize, Deserialize)]
pub struct Selection {
    #[serde(default)]
    pub can_withdraw: bool,
    #[serde(default)]
    pub withdrawn: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silence: Option<answers::Silence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operator_reply: Option<replies::Receipt>,
    pub comment: i64,
    pub cue: i64,
    pub state: String,
}
#[derive(Serialize, Deserialize)]
pub struct CueRecord {
    pub id: i64,
    pub kind: String,
    pub state: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Booking {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_model: Option<String>,
    pub room: i64,
    pub revision: i64,
    pub route: i64,
    pub request_id: String,
    /// Unix seconds; zero requests immediate playout against the service clock.
    pub start: i64,
    pub duration_secs: i64,
}
#[derive(Clone, Deserialize, Serialize)]
pub struct Route {
    #[serde(default)]
    pub scene_ready: bool,
    #[serde(default)]
    pub needs_source: bool,
    #[serde(default)]
    pub canvases: Vec<crate::canvas::Canvas>,
    #[serde(default)]
    pub actor_digest: Option<String>,
    pub id: i64,
    pub name: String,
    pub online: bool,
}
#[derive(Deserialize, Serialize)]
pub struct SceneChange {
    pub revision: i64,
    pub receipt: i64,
    pub output: String,
    pub sample_48k: i64,
    pub elapsed_ms: i64,
}
/// Historical decision for one claimed generation, independent of the
/// currently observed inventory and of actual model calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelDispatch {
    Matched,
    Fallback,
    Timeout,
    Recovery,
}
impl ModelDispatch {
    pub fn label(self) -> &'static str {
        match self {
            Self::Matched => "接单时已报告指定模型",
            Self::Fallback => "无可用匹配进程，按普通条件接单",
            Self::Timeout => "优先等待已结束，按普通条件接单",
            Self::Recovery => "故障接管不等待模型",
        }
    }
}

#[derive(Deserialize, Serialize)]
pub struct Run {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<recovery::Summary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transfers: Vec<transfer::Receipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_dispatch: Option<ModelDispatch>,
    #[serde(default)]
    pub output_quality: Option<crate::output_minutes::Summary>,
    #[serde(default)]
    pub resources: Vec<crate::resources::Minute>,
    /// Last grant to the database's expiry decision, for expired generations.
    #[serde(default)]
    pub lease_wait_ms: Option<i64>,
    /// Prior lease expiry to the new generation's first send report.
    #[serde(default)]
    pub restart_ms: Option<i64>,
    #[serde(default)]
    pub scene_changes: Vec<SceneChange>,
    #[serde(default)]
    pub node_name: Option<String>,
    pub generation: i32,
    pub runner: String,
    pub began: i64,
    pub ended: Option<i64>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Preview {
    pub show: i64,
    pub generation: i32,
    pub canvas: crate::canvas::Canvas,
    pub sample_48k: Option<i64>,
    pub age_ms: Option<i64>,
    /// Only sent when the current fresh frame differs from the client's cursor.
    pub jpeg: Option<String>,
}
pub const PREVIEW_FRESH_MS: u64 = 3000;
#[derive(Clone, Deserialize, Serialize)]
pub struct Show {
    #[serde(default)]
    pub time_revision: Option<i64>,
    #[serde(default)]
    pub series_number: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer: Option<transfer::Receipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_dispatch: Option<ModelDispatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_state: Option<preflight::ModelState>,
    #[serde(default)]
    pub scene_host: bool,
    #[serde(default)]
    pub scene_digest: Option<String>,
    #[serde(default)]
    pub backup_digest: Option<String>,
    #[serde(default)]
    pub scene_output: Option<String>,
    #[serde(default)]
    pub required_voice: Option<String>,
    #[serde(default)]
    pub asset_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_warning: Option<String>,
    pub runner: String,
    pub id: i64,
    pub room: i64,
    pub route: i64,
    pub revision: i64,
    pub title: String,
    pub starts: i64,
    pub ends: i64,
    pub starts_utc: String,
    pub ends_utc: String,
    pub state: String,
    pub attempts: i32,
    pub sent: bool,
}
/// Stable ID ordering keeps paging independent of rescheduling and clock changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SchedulePage {
    Home,
    Recent { before: Option<i64> },
    Exact { id: i64 },
    Series { id: i64 },
}

#[derive(Deserialize, Serialize)]
pub struct Calendar {
    #[serde(default)]
    pub page: Option<SchedulePage>,
    #[serde(default)]
    pub more: bool,
    pub room: i64,
    #[serde(default)]
    pub nodes: Vec<NodeRoute>,
    pub capacity: i32,
    pub routes: Vec<Route>,
    pub shows: Vec<Show>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Adapter {
    pub name: String,
    pub dedicated_mib: u64,
    pub shared_mib: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NodeHardware {
    #[serde(default)]
    pub voices: Option<Vec<crate::presenter::InstalledVoice>>,
    pub arch: String,
    pub cpu_threads: Option<usize>,
    /// None means that the operating system could not enumerate adapters.
    pub adapters: Option<Vec<Adapter>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NodeRoute {
    #[serde(default)]
    pub bound_scenes: Vec<String>,
    pub node: i64,
    pub name: String,
    pub route: i64,
    pub revision: i64,
    pub draining: bool,
    pub slots: Option<i32>,
    /// None if the deployment has no machine-wide limit.
    #[serde(default)]
    pub slot_available: Option<bool>,
    pub hardware: NodeHardware,
    pub workers: Vec<String>,
    pub last_seen: i64,
    pub active_show: Option<i64>,
}

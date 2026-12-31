use serde::{Deserialize, Serialize};
mod runs;
mod tracks;
pub use runs::{MediaRuns, PacketRun};
pub use tracks::{Gap, Tracks};

/// A transport state alone does not establish that this connection is still
/// sending. Use the same progress window in the operator UI and at commit.
pub const SEND_PROGRESS_MS: u64 = 3000;

pub fn current_connection(
    enabled: bool,
    state: &str,
    connection: i64,
    progress_age_ms: Option<u64>,
) -> Option<i64> {
    (enabled
        && state == "sending"
        && connection > 0
        && progress_age_ms.is_some_and(|age| age <= SEND_PROGRESS_MS))
    .then_some(connection)
}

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
/// Transport replies and local timing only. None of these fields can
/// establish that a platform player is showing the programme.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PeerMode {
    Probing,
    Passive,
    Ping,
    Ack,
}
/// Per-connection TCP measurements. The resolver's host and addresses must
/// never enter a status snapshot, saved session or exported diagnostic.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NetworkPath {
    pub ipv6: bool,
    pub attempts: u32,
    pub selected: u32,
    pub lookup_ms: u64,
    pub tcp_ms: u64,
}
impl NetworkPath {
    pub fn valid(self) -> bool {
        self.selected != 0 && self.selected <= self.attempts
    }
    pub fn summary(self) -> String {
        let family = if self.ipv6 { "IPv6" } else { "IPv4" };
        let mut text = format!(
            "{family} · 解析 {} ms · TCP {} ms",
            self.lookup_ms, self.tcp_ms
        );
        if self.attempts > 1 {
            text.push_str(&format!(
                " · 共尝试 {} 个地址，第 {} 个接通",
                self.attempts, self.selected
            ));
        }
        text
    }
}

/// External packets ready when an approved RTMP connection finishes opening.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct RelayOpening {
    pub age_ms: u64,
    pub packets: usize,
    pub bytes: usize,
    pub frames: usize,
}
impl RelayOpening {
    pub const MAX_PACKETS: usize = 96;
    pub const MAX_BYTES: usize = 8 * 1024 * 1024;
    pub const MAX_AGE_MS: u64 = 1000;

    pub fn valid(self) -> bool {
        self.frames > 0
            && self.frames <= self.packets
            && self.packets <= Self::MAX_PACKETS
            && (1..=Self::MAX_BYTES).contains(&self.bytes)
            && self.age_ms <= Self::MAX_AGE_MS
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct Link {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_opening: Option<RelayOpening>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<NetworkPath>,
    pub connect_ms: u64,
    pub keyframe_wait_ms: u64,
    pub peer_mode: PeerMode,
    pub ping_rtt_ms: Option<u64>,
    pub peer_age_ms: Option<u64>,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LinkFault {
    PeerTimeout,
    StaleQueue,
    TlsHandshake,
    Timeout,
    Closed,
    Refused,
    Overrun,
    Other,
}
impl LinkFault {
    pub fn from_code(code: &str) -> Self {
        match code {
            "peer_timeout" => Self::PeerTimeout,
            "stale_queue" => Self::StaleQueue,
            "queue_overrun" => Self::Overrun,
            "tls_handshake" => Self::TlsHandshake,
            "TimedOut" => Self::Timeout,
            "ConnectionRefused" => Self::Refused,
            "ConnectionReset" | "ConnectionAborted" | "UnexpectedEof" | "BrokenPipe" => {
                Self::Closed
            }
            _ => Self::Other,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::PeerTimeout => "对端反馈超时",
            Self::StaleQueue => "发送队列过旧",
            Self::Overrun => "发送队列溢出",
            Self::TlsHandshake => "TLS 握手失败",
            Self::Timeout => "连接或写入超时",
            Self::Refused => "目标拒绝连接",
            Self::Closed => "连接中断",
            Self::Other => "其他发送错误",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Delivery {
    /// Sender-side packet ages when the worker sampled this connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracks: Option<Tracks>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<crate::team::retry::Offer>,
    #[serde(default)]
    pub link: Option<Link>,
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

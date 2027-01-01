//! Per-user, durable broadcast sessions. The media worker owns the lease and the history writer.
mod answers;
pub mod background;
pub mod clips;
pub mod connections;
pub mod marks;
mod resources;
mod retention;
mod scene_plan;
mod video_input;
pub use video_input::CaptureSummary;
pub mod profile;
pub mod storage;
pub use answers::{Answer, DraftRecovery, PAGE_SIZE as ANSWER_PAGE_SIZE, replay};
pub mod timeline;
pub mod trial;
use orange_program::{recording::Run as RecordingRun, rundown::Rundown};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
    mpsc,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
pub fn user_data() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or("无法定位用户目录")?;
        Ok(home.join("Library/Application Support/Orange Streaming"))
    }
    #[cfg(not(target_os = "macos"))]
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("missing LOCALAPPDATA")?)
            .join("Orange Streaming"),
    )
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Launch {
    pub id: String,
    pub room_id: i64,
    pub revision: i64,
    pub title: String,
    pub actor_key: String,
}
impl Launch {
    pub fn valid(&self) -> bool {
        self.id.len() == 32
            && self.id.bytes().all(|b| b.is_ascii_hexdigit())
            && self.room_id > 0
            && self.revision > 0
            && self.title.len() <= 4096
            && self.actor_key.len() <= 256
    }
}
pub struct Target {
    transport: &'static str,
    pub ca_sha256: Option<String>,
    pub platform: orange_program::output::Platform,
    pub id: String,
    pub host: String,
    pub canvas: Option<orange_program::canvas::Canvas>,
    fingerprint: String,
}
impl Target {
    pub fn new(id: String, host: String, canonical_server: &str, key: &str) -> Self {
        let mut h = Sha256::new();
        h.update(canonical_server.as_bytes());
        h.update([0]);
        h.update(key.as_bytes());
        Self {
            id,
            host,
            transport: if canonical_server.starts_with("rtmps://") {
                "rtmps"
            } else {
                "rtmp"
            },
            ca_sha256: None,
            canvas: None,
            platform: Default::default(),
            fingerprint: format!("{:x}", h.finalize()),
        }
    }
}
/// Independent studios and rooms have separate histories but the same local
/// publisher namespace. Only the endpoint fingerprint is used as a filename.
/// Locks are released by the OS even when the publisher is forcibly stopped.
pub fn reserve_outputs(root: &Path, targets: &[Target]) -> Result<Vec<File>> {
    if targets.is_empty() {
        return Ok(vec![]);
    }
    let folder = root.join("publisher-leases");
    std::fs::create_dir_all(&folder)?;
    targets
        .iter()
        .map(|t| {
            let lock = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(folder.join(&t.fingerprint))?;
            lock.try_lock()
                .map_err(|_| "推流目标已被本机其他节目使用")?;
            Ok(lock)
        })
        .collect()
}
#[test]
fn studio_and_room_cannot_publish_the_same_endpoint() {
    let folder = tempfile::tempdir().unwrap();
    let endpoint = |id: &str| {
        Target::new(
            id.into(),
            "localhost".into(),
            "rtmp://localhost/live",
            "private-test",
        )
    };
    let first = reserve_outputs(folder.path(), &[endpoint("studio")]).unwrap();
    assert!(reserve_outputs(folder.path(), &[endpoint("room")]).is_err());
    drop(first);
    assert!(reserve_outputs(folder.path(), &[endpoint("room")]).is_ok());
}
fn db(dir: &Path) -> Result<Connection> {
    std::fs::create_dir_all(dir)?;
    let db = Connection::open(dir.join("studio.sqlite3"))?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("PRAGMA journal_mode=WAL;
        PRAGMA foreign_keys=ON;
        CREATE TABLE IF NOT EXISTS broadcasts(
          id TEXT PRIMARY KEY,room_id INTEGER NOT NULL,revision INTEGER NOT NULL,title TEXT NOT NULL,
          actor TEXT NOT NULL,mode TEXT NOT NULL,opening TEXT NOT NULL,started INTEGER NOT NULL,
          seen INTEGER NOT NULL,ended INTEGER,reason TEXT NOT NULL DEFAULT '',lost INTEGER NOT NULL DEFAULT 0);
        CREATE UNIQUE INDEX IF NOT EXISTS active_room ON broadcasts(room_id) WHERE ended IS NULL;
        CREATE INDEX IF NOT EXISTS room_broadcasts ON broadcasts(room_id,started DESC);
        CREATE TABLE IF NOT EXISTS broadcast_targets(
          session TEXT NOT NULL REFERENCES broadcasts(id),id TEXT NOT NULL,host TEXT NOT NULL,
          state TEXT NOT NULL DEFAULT 'waiting_source',bytes INTEGER NOT NULL DEFAULT 0,
          sending_ms INTEGER NOT NULL DEFAULT 0,retries INTEGER NOT NULL DEFAULT 0,
          PRIMARY KEY(session,id));
        CREATE TABLE IF NOT EXISTS output_claims(hash TEXT PRIMARY KEY,session TEXT NOT NULL REFERENCES broadcasts(id));
        CREATE TABLE IF NOT EXISTS broadcast_platforms(session TEXT NOT NULL,id TEXT NOT NULL,platform TEXT NOT NULL,
            PRIMARY KEY(session,id),FOREIGN KEY(session,id) REFERENCES broadcast_targets(session,id));
        CREATE TABLE IF NOT EXISTS broadcast_quality(
          session TEXT NOT NULL,id TEXT NOT NULL,skipped INTEGER NOT NULL,peak INTEGER NOT NULL,
          lagged INTEGER NOT NULL,kbps INTEGER,fps REAL,PRIMARY KEY(session,id),
          FOREIGN KEY(session,id) REFERENCES broadcast_targets(session,id));
        CREATE TABLE IF NOT EXISTS broadcast_transports(session TEXT NOT NULL,id TEXT NOT NULL,transport TEXT NOT NULL,ca_sha256 TEXT,
            PRIMARY KEY(session,id),FOREIGN KEY(session,id) REFERENCES broadcast_targets(session,id));
        CREATE TABLE IF NOT EXISTS broadcast_canvases(
          session TEXT NOT NULL,id TEXT NOT NULL,canvas TEXT NOT NULL,PRIMARY KEY(session,id),
          FOREIGN KEY(session,id) REFERENCES broadcast_targets(session,id));
        CREATE TABLE IF NOT EXISTS broadcast_rundowns(session TEXT PRIMARY KEY REFERENCES broadcasts(id),contents TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS recording_runs(
          session TEXT NOT NULL REFERENCES broadcasts(id),number INTEGER NOT NULL,stats TEXT NOT NULL,
          PRIMARY KEY(session,number));
        CREATE TABLE IF NOT EXISTS local_recordings(
          session TEXT NOT NULL REFERENCES broadcasts(id),path TEXT NOT NULL,canvas TEXT NOT NULL,
          bytes INTEGER NOT NULL,duration_ms INTEGER NOT NULL,complete INTEGER NOT NULL,
          PRIMARY KEY(session,path));
        CREATE TABLE IF NOT EXISTS expired_recordings(
          session TEXT NOT NULL,path TEXT NOT NULL,PRIMARY KEY(session,path),
          FOREIGN KEY(session,path) REFERENCES local_recordings(session,path));
        CREATE TABLE IF NOT EXISTS recording_copies(
          session TEXT NOT NULL,original TEXT NOT NULL,path TEXT NOT NULL,
          bytes INTEGER NOT NULL,frames INTEGER NOT NULL,
          PRIMARY KEY(session,path),
          FOREIGN KEY(session,original) REFERENCES local_recordings(session,path));
        CREATE TABLE IF NOT EXISTS viewer_checks(
          seq INTEGER PRIMARY KEY, session TEXT NOT NULL,target TEXT NOT NULL,request_id TEXT NOT NULL,
          at INTEGER NOT NULL,contents TEXT NOT NULL,UNIQUE(session,request_id),
          FOREIGN KEY(session,target) REFERENCES broadcast_targets(session,id));
        CREATE TABLE IF NOT EXISTS broadcast_events(
          seq INTEGER PRIMARY KEY,session TEXT NOT NULL REFERENCES broadcasts(id),at INTEGER NOT NULL,
          target TEXT NOT NULL,kind TEXT NOT NULL,detail TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS run_events ON broadcast_events(session,seq);
        CREATE INDEX IF NOT EXISTS run_scene_plans ON broadcast_events(session,seq DESC)
            WHERE kind IN ('auto_scene','playlist');")?;
    db.execute_batch(timeline::SCHEMA)?;
    db.execute_batch(resources::SCHEMA)?;
    db.execute_batch(connections::SCHEMA)?;
    db.execute_batch(trial::SCHEMA)?;
    db.execute_batch(trial::tracks::SCHEMA)?;
    db.execute_batch(answers::SCHEMA)?;
    db.execute_batch(replay::SCHEMA)?;
    db.execute_batch(marks::SCHEMA)?;
    db.execute_batch(retention::SCHEMA)?;
    db.execute_batch(clips::SCHEMA)?;
    Ok(db)
}
fn lease(dir: &Path, id: &str) -> Result<File> {
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid session identity".into());
    }
    let folder = dir.join("session-leases");
    std::fs::create_dir_all(&folder)?;
    Ok(OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder.join(id))?)
}
fn event(
    tx: &Transaction<'_>,
    id: &str,
    at: i64,
    target: &str,
    kind: &str,
    detail: &str,
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO broadcast_events(session,at,target,kind,detail) VALUES(?1,?2,?3,?4,?5)",
        params![id, at, target, kind, detail],
    )?;
    Ok(())
}
fn finish(tx: &Transaction<'_>, id: &str, at: i64, reason: &str) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE broadcasts SET ended=MAX(started,?2),reason=?3 WHERE id=?1 AND ended IS NULL",
        params![id, at, reason],
    )?;
    tx.execute("DELETE FROM output_claims WHERE session=?1", [id])?;
    event(tx, id, at, "", "ended", reason)
}
fn reconcile(tx: &Transaction<'_>, dir: &Path) -> Result<()> {
    let active = tx
        .prepare("SELECT id,seen FROM broadcasts WHERE ended IS NULL")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, seen) in active {
        let lock = lease(dir, &id)?;
        match lock.try_lock() {
            Ok(()) => {
                finish(tx, &id, seen, "worker_lost")?;
                background::discard_abandoned(dir, &id);
            }
            Err(TryLockError::WouldBlock) => (),
            Err(TryLockError::Error(e)) => return Err(e.into()),
        }
    }
    Ok(())
}

struct Quality {
    link: Option<orange_program::viewing::Link>,
    interval_peak: Option<u64>,
    skipped: u64,
    peak: u64,
    lagged: u64,
    kbps: Option<u64>,
    fps: Option<f64>,
}
impl Quality {
    fn read(v: &Value) -> Option<Self> {
        Some(Self {
            link: serde_json::from_value(v.clone()).ok(),
            interval_peak: v["interval_peak"].as_u64(),
            skipped: v["skipped_frames"].as_u64()?,
            peak: v["queue_peak"].as_u64()?,
            lagged: v["lagged_packets"].as_u64()?,
            kbps: v["media_kbps"].as_u64(),
            fps: v["video_fps"].as_f64(),
        })
    }
}
struct Entry {
    connection: Option<connections::Sample>,
    answer: Option<answers::Update>,
    elapsed: u64,
    quality: Option<Box<Quality>>,
    at: i64,
    target: Option<String>,
    state: Option<String>,
    bytes: Option<u64>,
    note: Option<(String, String)>,
}
fn ticker_label(msg: &Value) -> Option<&'static str> {
    match msg.get("ticker") {
        None | Some(Value::Null) => Some(""),
        Some(t) => match t.as_str()? {
            "left" => Some(" · 向左滚动"),
            "right" => Some(" · 向右滚动"),
            _ => None,
        },
    }
}

impl Entry {
    fn from_signal(v: &Value, elapsed: u64) -> Option<Self> {
        let at = now();
        let target = v["destination"].as_str().map(str::to_owned);
        let state = target
            .as_ref()
            .and_then(|_| v["state"].as_str())
            .map(str::to_owned);
        let bytes = v["completed_bytes"].as_u64().or(v["media_bytes"].as_u64());
        // Only these fields are safe to persist. Never serialize raw monitor or command objects.
        let note = if let Some(source) = v["source"].as_str() {
            Some(("source".into(), source.into()))
        } else if let Some(msg) = v.get("scene_card_event") {
            let ticker = ticker_label(msg)?;
            let action = match msg["action"].as_str()? {
                "armed" => "已安排",
                "narration_started" => "开始朗读",
                "narration_finished" => "朗读完毕",
                "narration_stopped" => "取消朗读",
                "narration_busy" => "主持通道被占用，取消本次朗读",
                "shown" => "显示",
                "hidden" => "手动撤下",
                "take" => "切场撤下",
                "expired" => "计时结束",
                "covered" => "进入备用",
                "overridden" => "独立信息卡优先",
                "detached" => "后台交接",
                "stopped" => "轮播停止",
                "replaced" => "新轮播替换",
                _ => return None,
            };
            Some((
                "scene_card".into(),
                format!(
                    "轮播 #{} · 第 {} 轮 · 第 {} 项 · {action}{ticker} · {} ms",
                    msg["run"].as_u64()?,
                    msg["round"].as_u64()?,
                    msg["index"].as_u64()?,
                    msg["sample_48k"].as_u64()? / 48
                ),
            ))
        } else if let Some(msg) = v.get("card_event") {
            let action = match msg["action"].as_str()? {
                "shown" => "显示",
                "hidden" => "手动撤下",
                "replaced" => "已替换",
                "expired" => "计时结束",
                "covered" => "进入备用",
                "scene_changed" => "场景已变化",
                "source_lost" => "评论来源断开",
                "controller_lost" => "上屏授权到期",
                "detached" => "后台交接",
                "paused" => "暂停信息卡轮播",
                "resumed" => "继续信息卡轮播",
                "advanced" => "提前切入",
                "gap" => "进入空档",
                "complete" => "信息卡轮播结束",
                _ => return None,
            };
            if !msg["ticker"].is_null()
                && (!msg["poll"].is_null()
                    || !msg["item"].is_null()
                        && (!msg["item"]["index"].is_u64() || !msg["origin"].is_null()))
            {
                return None;
            }
            let ticker = ticker_label(msg)?;
            let reply = msg.get("reply").map_or(Some(false), Value::as_bool)?;
            if reply
                && (msg["origin"].is_null() || !msg["item"].is_null() || !msg["poll"].is_null())
            {
                return None;
            }
            let automatic = match msg.get("keyword_reply") {
                None | Some(Value::Bool(false)) => "",
                Some(Value::Bool(true)) if reply => " · 关键词回应",
                _ => return None,
            };
            let spoken = match msg.get("read_aloud") {
                None | Some(Value::Bool(false)) => "",
                Some(Value::Bool(true))
                    if msg["poll"].is_null() && msg["origin"].is_null() && !reply =>
                {
                    " · 已授权朗读"
                }
                _ => return None,
            };
            let origin = if !msg["poll"].is_null() {
                let summary: orange_program::scene::card::poll::Summary =
                    serde_json::from_value(msg["poll"].clone()).ok()?;
                summary.label()?
            } else if let Some(index) = msg["item"]["index"].as_u64() {
                let total = msg["item"]["total"].as_u64()?;
                let round = msg["item"]["round"].as_u64()?;
                if index == 0
                    || index > total
                    || total > orange_program::scene::card::deck::MAX_CARDS as u64
                    || round == 0
                {
                    return None;
                }
                format!("第 {round} 轮 · 第 {index}/{total} 张")
            } else if msg["origin"].is_null() {
                "手动".to_owned()
            } else {
                let tag: orange_program::scene::card::Origin =
                    serde_json::from_value(msg["origin"].clone()).ok()?;
                if tag.practice() {
                    if reply {
                        "模拟回复 · 仅录像"
                    } else {
                        "模拟提问 · 仅录像"
                    }
                    .into()
                } else if tag.valid() {
                    let kind = if reply { "主播回复" } else { "评论" };
                    format!("{kind} · 目标 {} · 连接 #{}", tag.target, tag.connection)
                } else {
                    return None;
                }
            };
            Some((
                "live_card".into(),
                format!(
                    "#{} · {action} · {origin}{automatic}{ticker}{spoken} · {} ms",
                    msg["revision"].as_u64()?,
                    msg["sample_48k"].as_u64()? / 48
                ),
            ))
        } else if let Some(msg) = v.get("publication_schedule_event") {
            let e: orange_program::end_timer::publication::Event =
                serde_json::from_value(msg.clone()).ok()?;
            if !e.valid() {
                return None;
            }
            Some((
                "publication_schedule".into(),
                serde_json::to_string(&e).ok()?,
            ))
        } else if let Some(msg) = v.get("playlist_event") {
            let e: orange_program::scene::playlist::Event =
                serde_json::from_value(msg.clone()).ok()?;
            if !e.valid() {
                return None;
            }
            Some(("playlist".into(), serde_json::to_string(&e).ok()?))
        } else if let Some(msg) = v.get("auto_scene_event") {
            let event: orange_program::scene::automation::Event =
                serde_json::from_value(msg.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("auto_scene".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("gesture_cue_event") {
            let receipt: orange_program::gesture::script::Receipt =
                serde_json::from_value(value.clone()).ok()?;
            if !receipt.valid() {
                return None;
            }
            Some(("gesture_cue".into(), serde_json::to_string(&receipt).ok()?))
        } else if let Some(value) = v.get("gesture_event") {
            let event: orange_program::gesture::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() || event.end_48k.is_none() {
                return None;
            }
            Some((
                "presenter_gesture".into(),
                serde_json::to_string(&event).ok()?,
            ))
        } else if let Some(value) = v.get("media_cue_event") {
            let event: orange_program::scene::media::cue::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("media_cue".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("picture_event") {
            let event: orange_program::video::watch::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("picture_watch".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("mix_loudness") {
            let report: orange_program::mix::loudness::Report =
                serde_json::from_value(value.clone()).ok()?;
            if !report.valid() {
                return None;
            }
            Some(("mix_loudness".into(), serde_json::to_string(&report).ok()?))
        } else if let Some(value) = v.get("silence_event") {
            let event: orange_program::mix::silence::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("silence_watch".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("recording_recovery_event") {
            let event: orange_program::recording::split::RecoveryReport =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some((
                "recording_recovery".into(),
                serde_json::to_string(&event).ok()?,
            ))
        } else if let Some(value) = v.get("mix_memory_event") {
            let event: orange_program::mix::memory::Receipt =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("mix_memory".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("output_mask_event") {
            let event: orange_program::scene::capture::curtain::regions::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("output_mask".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("capture_hold_event") {
            let event: orange_program::scene::capture::curtain::hold::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("capture_hold".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("capture_cover_event") {
            let e: orange_program::scene::capture::curtain::Event =
                serde_json::from_value(value.clone()).ok()?;
            Some(("capture_cover".into(), serde_json::to_string(&e).ok()?))
        } else if let Some(value) = v.get("input_mute_event") {
            let event: orange_program::mix::input_mute::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("input_mute".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("media_fade_event") {
            let event: orange_program::mix::media_fade::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("media_fade".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("placement_event") {
            let event: orange_program::scene::live_layers::placement::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("placement".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("layer_mix_event") {
            let event: orange_program::scene::live_layers::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("layer_mix".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("slideshow_event") {
            let event: orange_program::scene::slideshow::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("slideshow".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("scene_text_event") {
            let event: orange_program::scene::live_text::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("scene_text".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("scene_timer_event") {
            let event: orange_program::scene::timer::live::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("scene_timer".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(value) = v.get("recording_start_event") {
            let event: orange_program::end_timer::start::Event =
                serde_json::from_value(value.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some((
                "recording_start".into(),
                serde_json::to_string(&event).ok()?,
            ))
        } else if let Some(timer) = v.get("recording_timer_event") {
            let event: orange_program::end_timer::RecordingEvent =
                serde_json::from_value(timer.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some((
                "recording_timer".into(),
                serde_json::to_string(&event).ok()?,
            ))
        } else if let Some(timer) = v.get("end_timer_event") {
            let event: orange_program::end_timer::Event =
                serde_json::from_value(timer.clone()).ok()?;
            if !event.valid() {
                return None;
            }
            Some(("end_timer".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(end) = v["ingest_end"].as_str() {
            let reason = match end {
                "publisher" => "上游已发送结束指令",
                "operator" => "本机已停止接收",
                "eof" => "上游连接关闭，未收到结束指令",
                "error" => "上游连接异常结束",
                _ => return None,
            };
            Some(("ingest_end".into(), reason.into()))
        } else if let Some(stats) = v.get("ingest_integrity") {
            let corrected = stats["corrected"].as_u64()?;
            let discarded = stats["discarded"].as_u64()?;
            let malformed = stats["malformed"].as_u64()?;
            Some((
                "ingest_integrity".into(),
                format!(
                    "修正视频标签 {corrected} 次，跳过 {discarded} 包，其中格式异常 {malformed} 包"
                ),
            ))
        } else if let Some(number) = v["manual_reconnect"].as_i64() {
            if number <= 0 || target.is_none() || state.as_deref() != Some("connecting") {
                return None;
            }
            Some(("manual_reconnect".into(), number.to_string()))
        } else if let Some(state) = v["track_event"].as_str() {
            let link = v["link_number"].as_i64().filter(|n| *n > 0)?;
            let label = match state {
                "video" => "视频发送停顿，音频仍有进度",
                "audio" => "音频发送停顿，视频仍有进度",
                "both" => "音视频发送停顿",
                "resumed" => "音频和视频均已恢复发送",
                _ => return None,
            };
            Some(("track_progress".into(), format!("连接 {link} · {label}")))
        } else if v["publish_cutoff"] == true {
            Some((
                "publish_end".into(),
                "推流收尾超过时限，未完成的连接已关闭".into(),
            ))
        } else if let Some(end) = v["publish_end"].as_str() {
            let reason = match end {
                "sent" => "本机已写出结束指令",
                "unconfirmed" => "未确认结束指令写出",
                "timeout" => "结束指令写入超时",
                _ => return None,
            };
            Some(("publish_end".into(), reason.into()))
        } else if let Some(enabled) = v["enabled"].as_bool() {
            Some((
                "operator".into(),
                if enabled {
                    "target_enabled"
                } else {
                    "target_disabled"
                }
                .into(),
            ))
        } else if let Some(stop) = v.get("programme_silence") {
            let kind = if stop["had_audio"].as_bool()? {
                "上一帧有角色声音"
            } else {
                "上一帧无角色声音"
            };
            Some((
                "voice_stop".into(),
                format!(
                    "打断 #{} · {kind} · 本机处理 {:.3} ms · 淡出 {} 点 · 节目采样 {}",
                    stop["generation"].as_u64()?,
                    stop["stop_us"].as_u64()? as f64 / 1000.,
                    stop["release_samples"].as_u64()?,
                    stop["sample_48k"].as_u64()?
                ),
            ))
        } else if v["cue"]["guide"].is_object()
            && (v["cue"]["state"] == "thinking"
                || v["cue"]["manual"] == true && v["cue"]["state"] == "awaiting_review")
        {
            let count = v["cue"]["picked_slots"].as_array()?.len();
            let method = if v["cue"]["manual"] == true {
                "人工拟答"
            } else {
                "模型拟答"
            };
            Some((
                "material_question".into(),
                format!(
                    "资料问答 #{} · {method} · 指定 {count} 条资料",
                    v["cue"]["generation"].as_u64()?
                ),
            ))
        } else if v["cue"]["comment"].is_object()
            && (v["cue"]["state"] == "thinking"
                || (v["cue"]["state"] == "awaiting_review" && v["cue"]["manual"] == true))
        {
            let tag = &v["cue"]["comment"];
            if tag["target"] == 0 {
                Some((
                    "practice_question".into(),
                    format!(
                        "模拟选答 #{} · 问答 #{}",
                        tag["number"].as_u64()?,
                        v["cue"]["generation"].as_u64()?
                    ),
                ))
            } else {
                Some((
                    "comment_selected".into(),
                    format!(
                        "选答 #{} · 目标 {} · 连接 #{} · 问答 #{}",
                        tag["number"].as_u64()?,
                        tag["target"].as_u64()?,
                        tag["connection"].as_i64()?,
                        v["cue"]["generation"].as_u64()?
                    ),
                ))
            }
        } else if let Some(cue) = v["cue"]["state"].as_str() {
            Some((
                "cue".into(),
                format!("{} {cue}", v["cue"]["generation"].as_u64().unwrap_or(0)),
            ))
        } else if let Some(action) = v["studio_publication"].as_str() {
            let detail = match action {
                "armed" => "先录后推，等待手动启用目标".to_owned(),
                "changed" => match v["count"].as_u64()? {
                    0 => "已停用全部推流目标".to_owned(),
                    n @ 1..=16 => format!("已启用 {n} 路推流目标，发送状态另计"),
                    _ => return None,
                },
                _ => return None,
            };
            Some(("operator".into(), detail))
        } else if let Some(action) = v["studio_handoff"].as_str() {
            let detail = match action {
                "detached" => "已选择后台继续",
                "resumed" => "工作台重新连接",
                _ => return None,
            };
            Some(("studio_handoff".into(), detail.into()))
        } else if let Some(edit) = v.get("audio_input") {
            let input = match edit["input"].as_str()? {
                "microphone" => "麦克风",
                "system" => "系统声音",
                _ => return None,
            };
            let action = match edit["state"].as_str()? {
                "connected" => "接入",
                "disconnected" => "断开",
                "timeout" => "切换超时，原输入保持不变",
                "unavailable" => "无法接入，原输入保持不变",
                _ => return None,
            };
            Some((
                "audio_input".into(),
                format!(
                    "{input} · {action} · {} ms",
                    edit["sample_48k"].as_u64()? / 48
                ),
            ))
        } else if let Some(capture) = v.get("video_input") {
            let event: orange_program::scene::capture::health::Event =
                serde_json::from_value(capture.clone()).ok()?;
            if !event.valid_timing() {
                return None;
            }
            Some(("video_input".into(), serde_json::to_string(&event).ok()?))
        } else if let Some(clock) = v.get("audio_clock") {
            let input = match clock["input"].as_str()? {
                "microphone" => "麦克风",
                "system" => "系统声音",
                _ => return None,
            };
            let active = clock["active"].as_u64()?;
            let recovery = clock["recovery_dropped"]
                .as_u64()
                .filter(|&n| n > 0)
                .map(|n| format!("（其中恢复时清理 {n} 点）"))
                .unwrap_or_default();
            let breaks = clock["signal_breaks"]
                .as_u64()
                .map(|n| format!("，信号中断 {n} 次"))
                .unwrap_or_default();
            let waits = clock["space_waits"].as_u64().unwrap_or_default();
            let pressure = if waits > 0 {
                let mut note = format!(
                    "，等待缓冲空间 {waits} 次，超时 {} 次",
                    clock["space_timeouts"].as_u64()?
                );
                if let (Some(packets), Some(samples)) = (
                    clock["split_packets"].as_u64(),
                    clock["prefix_samples"].as_u64(),
                ) && packets > 0
                    && packets <= waits
                {
                    note.push_str(&format!("，分批接收 {packets} 包，先入队 {samples} 点"));
                }
                if let (Some(us), Some(dropped)) = (
                    clock["max_space_wait_us"].as_u64(),
                    clock["timeout_dropped"].as_u64(),
                ) {
                    note.push_str(&format!(
                        "，最长等待 {:.2} ms，超时丢弃 {dropped} 点",
                        us as f64 / 1000.
                    ));
                }
                note
            } else {
                String::new()
            };
            let range = if active == 0 {
                "未收到完整音频块".to_owned()
            } else {
                format!(
                    "缓冲 {}–{} ms · 校正峰值 {} ppm",
                    clock["min_ms"].as_u64()?,
                    clock["max_ms"].as_u64()?,
                    clock["peak_ppm"].as_u64()?
                )
            };
            Some((
                "audio_clock".into(),
                format!(
                    "{input} · 第 {} 分钟 · 完整块 {active}/{} · {range} · 累计调节 {:+} 点，缺块 {} 次，丢弃 {} 点{recovery}，重连 {} 次{breaks}{pressure}",
                    clock["minute"].as_u64()?.checked_add(1)?,
                    clock["blocks"].as_u64()?,
                    clock["adjusted"].as_i64()?,
                    clock["gaps"].as_u64()?,
                    clock["dropped"].as_u64()?,
                    clock["reconnects"].as_u64()?
                ),
            ))
        } else if let Some(info) = v.get("encoder_event") {
            let canvas: orange_program::canvas::Canvas =
                serde_json::from_value(info["canvas"].clone()).ok()?;
            let state = if info["recovering"].as_bool()? {
                match info["cause"].as_str() {
                    Some("timeout") => "中断，等待编码超时",
                    Some("encoder_error") => "中断，重新打开编码器",
                    Some("closed") => "中断，编码线程已退出",
                    _ => "中断",
                }
            } else {
                "关键帧恢复"
            };
            Some((
                "encoder".into(),
                format!(
                    "{}{} · 第 {} 次{} · {} ms · 累计跳过 {} 帧",
                    canvas.label(),
                    match info["role"].as_str() {
                        Some("clean") => " 净版录像",
                        Some("recording") => " 录像",
                        Some("programme") => " 节目",
                        _ => "",
                    },
                    info["gaps"].as_u64()?,
                    state,
                    info["duration_ms"].as_u64()?,
                    info["skipped"].as_u64()?
                ),
            ))
        } else if let Some(profile) = v.get("video_profile") {
            let profile =
                serde_json::from_value::<orange_program::video::Profile>(profile.clone()).ok()?;
            profile.validate().ok()?;
            Some(("video_profile".into(), profile.description()))
        } else if let Some(active) = v["standby_event"]["active"].as_bool() {
            let e = &v["standby_event"];
            let kind = if e["replaced"] == true {
                if e["custom_backup"] == true {
                    "更换备用画面".to_owned()
                } else {
                    "改用内置暂停画面".to_owned()
                }
            } else if active {
                match serde_json::from_value::<orange_program::scene::capture::Loss>(
                    e["trigger"].clone(),
                ) {
                    Ok(loss) => format!("来源中断备用 · {}", loss.description()),
                    Err(_) => "紧急备用".to_owned(),
                }
            } else if e["fallback"] == true {
                "角色中断备用".to_owned()
            } else {
                "恢复节目".to_owned()
            };
            let cover = if e["custom_backup"] == true && (active || e["fallback"] == true) {
                if e["backup_missing"] == true {
                    " · 内置暂停画面（备用媒体不可用）"
                } else {
                    " · 自定义静音场景"
                }
            } else {
                ""
            };
            Some((
                "standby".into(),
                format!(
                    "{kind}{cover} · {} ms · 切换 {} ms",
                    e["sample_48k"].as_u64()? / 48,
                    e["elapsed_ms"].as_u64()?
                ),
            ))
        } else if let Some(human) = v["handoff_event"]["human"].as_bool() {
            let sample = v["handoff_event"]["sample_48k"].as_u64()?;
            let name = if human {
                "真人接管"
            } else {
                "交还角色"
            };
            Some(("handoff".into(), format!("{name} · {} ms", sample / 48)))
        } else if let Some(n) = v["backup_voice_event"]["generation"].as_u64() {
            let why = match v["backup_voice_event"]["reason"].as_str()? {
                "operator" => "手动",
                "synthesis" => "语音合成失败",
                _ => return None,
            };
            Some(("backup_voice".into(), format!("第 {n} 轮 · {why}")))
        } else if let Some(revision) = v["caption_event"]["revision"].as_u64() {
            let at = v["caption_event"]["sample_48k"].as_u64()?;
            Some((
                "caption_layout".into(),
                format!("v{revision} · {} ms", at / 48),
            ))
        } else if let Some(state) = v["recording_event"].as_str() {
            Some(("recording".into(), state.into()))
        } else if let Some(id) = v["scene_event"]["id"].as_u64() {
            let version = v["scene_event"]["version"].as_u64()?;
            let sample = v["scene_event"]["sample_48k"].as_u64()?;
            let effect = serde_json::from_value::<orange_program::scene::transition::Transition>(
                v["scene_event"]["transition"].clone(),
            )
            .ok()
            .filter(|t| t.duration_ms > 0 && t.validate().is_ok())
            .map(|t| format!(" · {} {} ms", t.effect.label(), t.duration_ms))
            .unwrap_or_default();
            Some((
                "scene_take".into(),
                format!("#{id} · v{} · {} ms{effect}", version + 1, sample / 48),
            ))
        } else if let Some(kind) = v["script_event"]["kind"].as_str() {
            let index = v["script_event"]["index"]
                .as_u64()
                .map(|i| (i + 1).to_string())
                .unwrap_or_else(|| "-".into());
            Some((
                "script".into(),
                format!(
                    "{kind} · {index} · {}",
                    v["script_event"]["cycle"].as_u64().unwrap_or(0)
                ),
            ))
        } else if v["programme"]["state"] == "fallback" {
            Some(("renderer".into(), "fallback".into()))
        } else {
            v["error_kind"]
                .as_str()
                .filter(|_| target.is_some())
                .map(|kind| ("output_error".into(), kind.into()))
        };
        if note.is_none() && state.is_none() && bytes.is_none() {
            return None;
        }
        Some(Self {
            elapsed,
            connection: connections::Sample::read(v),
            at,
            target,
            answer: answers::Update::read(&v["cue"]),
            quality: Quality::read(&v["quality"]).map(Box::new),
            state,
            bytes,
            note,
        })
    }
}
enum Work {
    Entry(Entry),
    Resources(orange_program::resources::Minute),
    Recording(RecordingFile),
    Kept(
        orange_program::recording::retention::Keep,
        String,
        mpsc::SyncSender<bool>,
    ),
    Bookmark(marks::Mark, mpsc::SyncSender<bool>),
    Replay(clips::Clip, mpsc::SyncSender<bool>),
    RecordingRun(RecordingRun),
    End(String),
}
#[derive(Clone)]
pub struct Reporter {
    start: Instant,
    tx: mpsc::SyncSender<Work>,
    lost: Arc<AtomicU64>,
    failed: Arc<std::sync::atomic::AtomicBool>,
}
impl Reporter {
    /// All connections within a session use this single monotonic origin.
    pub fn origin(&self) -> Instant {
        self.start
    }
    pub fn elapsed_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
    pub fn resources(&self, minute: orange_program::resources::Minute) {
        if !minute.valid() || self.tx.try_send(Work::Resources(minute)).is_err() {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
    // Paths belong exclusively to local history. Never put them into the
    // general event stream, stdout, or diagnostics exported by the operator.
    pub fn recording_run(&self, run: RecordingRun) {
        if self.tx.try_send(Work::RecordingRun(run)).is_err() {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
    pub fn recording(&self, file: RecordingFile) {
        if self.tx.try_send(Work::Recording(file)).is_err() {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
    pub fn status(&self) -> (bool, u64) {
        (
            !self.failed.load(Ordering::Acquire),
            self.lost.load(Ordering::Relaxed),
        )
    }
    pub fn observe(&self, signal: &Value) {
        if let Some(e) = Entry::from_signal(signal, self.start.elapsed().as_millis() as u64)
            && self.tx.try_send(Work::Entry(e)).is_err()
        {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
}
#[derive(Clone)]
struct Output {
    timeline: timeline::Timeline,
    progress: trial::Tracker,
    state: String,
    total: u64,
    attempt: u64,
    sending_ms: u64,
    retries: u64,
    updated: i64,
}
impl Output {
    fn advance(&mut self, at: i64) {
        if self.state == "sending" {
            self.sending_ms += at.saturating_sub(self.updated).max(0) as u64;
        }
        self.updated = self.updated.max(at);
    }
    fn save(&self, tx: &Transaction<'_>, session: &str, id: &str) -> rusqlite::Result<()> {
        tx.execute("UPDATE broadcast_targets SET state=?3,bytes=?4,sending_ms=?5,retries=?6 WHERE session=?1 AND id=?2",
            params![session,id,self.state,self.total,self.sending_ms,self.retries])?;
        Ok(())
    }
}
pub struct Journal {
    reporter: Reporter,
    thread: Option<std::thread::JoinHandle<Result<()>>>,
    _owner: File,
}
impl Journal {
    pub fn begin(
        dir: &Path,
        spec: &Launch,
        mode: &str,
        opening: &str,
        targets: &[Target],
    ) -> Result<Self> {
        Self::begin_programme(dir, spec, mode, opening, &Rundown::default(), targets)
    }
    pub fn begin_programme(
        dir: &Path,
        spec: &Launch,
        mode: &str,
        opening: &str,
        sheet: &Rundown,
        targets: &[Target],
    ) -> Result<Self> {
        sheet.validate(true)?;
        if !spec.valid() {
            return Err("invalid session metadata".into());
        }
        let mut connection = db(dir)?;
        let lock = lease(dir, &spec.id)?;
        lock.try_lock()
            .map_err(|_| "session already has an owner")?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        reconcile(&tx, dir)?;
        let start = now();
        tx.execute("INSERT INTO broadcasts(id,room_id,revision,title,actor,mode,opening,started,seen) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8)",
            params![spec.id,spec.room_id,spec.revision,spec.title,spec.actor_key,mode,opening,start])
            .map_err(|e|format!("无法创建场次，房间可能已在直播：{e}"))?;
        let mut outputs = HashMap::new();
        tx.execute(
            "INSERT INTO broadcast_rundowns VALUES(?1,?2)",
            params![spec.id, serde_json::to_string(sheet)?],
        )?;
        for target in targets {
            tx.execute(
                "INSERT INTO output_claims VALUES(?1,?2)",
                params![target.fingerprint, spec.id],
            )
            .map_err(|_| "推流目标已被进行中的场次占用，或无法登记目标")?;
            tx.execute(
                "INSERT INTO broadcast_targets(session,id,host) VALUES(?1,?2,?3)",
                params![spec.id, target.id, target.host],
            )?;
            tx.execute(
                "INSERT INTO progress_sources(session,id,loopback) VALUES(?1,?2,?3)",
                params![
                    spec.id,
                    target.id,
                    orange_program::output::is_loopback(&target.host)
                ],
            )?;
            if let Some(canvas) = target.canvas {
                tx.execute(
                    "INSERT INTO broadcast_canvases(session,id,canvas) VALUES(?1,?2,?3)",
                    params![spec.id, target.id, canvas.key()],
                )?;
            }
            tx.execute(
                "INSERT INTO broadcast_transports VALUES(?1,?2,?3,?4)",
                params![spec.id, target.id, target.transport, target.ca_sha256],
            )?;
            if target.platform != orange_program::output::Platform::Custom {
                tx.execute(
                    "INSERT INTO broadcast_platforms VALUES(?1,?2,?3)",
                    params![spec.id, target.id, target.platform.key()],
                )?;
            }
            outputs.insert(
                target.id.clone(),
                Output {
                    timeline: Default::default(),
                    progress: Default::default(),
                    state: "waiting_source".into(),
                    total: 0,
                    attempt: 0,
                    sending_ms: 0,
                    retries: 0,
                    updated: start,
                },
            );
        }
        event(&tx, &spec.id, start, "", "started", mode)?;
        tx.commit()?;
        let session = spec.id.clone();
        let (send, recv) = mpsc::sync_channel(256);
        let lost = Arc::new(AtomicU64::new(0));
        let failed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let reporter = Reporter {
            start: Instant::now(),
            tx: send,
            lost: Arc::clone(&lost),
            failed: Arc::clone(&failed),
        };
        let thread = std::thread::spawn(move || {
            let result = write_events(&mut connection, &session, outputs, recv, &lost);
            if result.is_err() {
                failed.store(true, Ordering::Release);
            }
            result
        });
        Ok(Self {
            reporter,
            thread: Some(thread),
            _owner: lock,
        })
    }
    pub fn reporter(&self) -> Reporter {
        self.reporter.clone()
    }
    pub fn close(&mut self, reason: &str) -> Result<()> {
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        let _ = self.reporter.tx.send(Work::End(reason.into()));
        thread
            .join()
            .map_err(|_| "history writer stopped unexpectedly")?
    }
}
impl Drop for Journal {
    fn drop(&mut self) {
        let _ = self.close("worker_error");
    }
}

pub struct Summary {
    pub id: String,
    pub title: String,
    pub start: String,
    pub end: Option<String>,
    pub duration_ms: i64,
    pub reason: String,
}
pub struct RunningRoom {
    pub id: i64,
    pub session: String,
    pub elapsed_ms: i64,
    pub sending: u32,
    pub retrying: u32,
    pub targets: u32,
    pub stale: bool,
    /// Validated from the most recent scene event. Never a control token.
    pub scene_plan: Option<String>,
}
pub fn running(dir: &Path) -> Result<Vec<RunningRoom>> {
    let mut db = db(dir)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    reconcile(&tx, dir)?;
    let rows = tx
        .prepare(
            "SELECT b.room_id,MAX(0,?1-b.started),COUNT(t.id),
        SUM(CASE WHEN t.state='sending' THEN 1 ELSE 0 END),
        SUM(CASE WHEN t.state='retrying' THEN 1 ELSE 0 END),?1-b.seen>10000,
        b.lost,e.kind,CASE WHEN length(CAST(e.detail AS BLOB))<=4096 THEN e.detail END,b.id
        FROM broadcasts b LEFT JOIN broadcast_targets t ON t.session=b.id
        LEFT JOIN broadcast_events e ON e.seq=(
            SELECT seq FROM broadcast_events WHERE session=b.id AND kind IN ('auto_scene','playlist')
            ORDER BY seq DESC LIMIT 1)
        WHERE b.ended IS NULL GROUP BY b.id ORDER BY b.room_id",
        )?
        .query_map([now()], |r| {
            let stale=r.get::<_,bool>(5)?;
            let scene_plan=if stale || r.get::<_,i64>(6)?!=0{
                None
            }else{
                r.get::<_,String>(7).ok().zip(r.get::<_,String>(8).ok())
                    .and_then(|(kind,detail)|scene_plan::summary(&kind,&detail))
            };
            Ok(RunningRoom {
                scene_plan,
                session:r.get(9)?,
                id: r.get(0)?,
                elapsed_ms: r.get(1)?,
                targets: r.get(2)?,
                sending: r.get(3)?,
                retrying: r.get(4)?,
                stale,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    tx.commit()?;
    Ok(rows)
}
pub struct Stats {
    pub connections: connections::Summary,
    pub minutes: Vec<timeline::Minute>,
    pub interruptions: Vec<timeline::Interruption>,
    pub transport: Option<String>,
    pub ca_sha256: Option<String>,
    pub platform: String,
    pub canvas: String,
    pub id: String,
    pub host: String,
    pub state: String,
    pub bytes: u64,
    pub sending_ms: u64,
    pub retries: u64,
}
pub struct RecordingFile {
    pub kept: bool,
    pub expired: bool,
    pub path: String,
    pub canvas: String,
    pub bytes: u64,
    pub duration_ms: u64,
    pub complete: bool,
}
pub struct Recovered {
    pub original: String,
    pub path: String,
    pub bytes: u64,
    pub frames: u64,
}

/// Link a completed copy without changing the original segment's status.
/// Recovery paths are strictly local and are omitted from diagnostic exports.
pub fn register_copy(
    dir: &Path,
    room: i64,
    id: &str,
    source: &Path,
    copy: &orange_program::recording::recovery::Copy,
) -> Result<()> {
    let original = source.to_str().ok_or("无法识别原录像路径")?;
    let path = copy.path.to_str().ok_or("无法识别副本路径")?;
    if path == original
        || copy.bytes == 0
        || copy.source.frames == 0
        || !copy.path.is_file()
        || copy.path.metadata()?.len() != copy.bytes
    {
        return Err("无法核对恢复副本".into());
    }
    let count = db(dir)?.execute(
        "INSERT INTO recording_copies(session,original,path,bytes,frames)
        SELECT r.session,r.path,?4,?5,?6 FROM local_recordings r JOIN broadcasts b ON b.id=r.session
        WHERE b.room_id=?1 AND r.session=?2 AND r.path=?3 AND b.ended IS NOT NULL
        AND NOT EXISTS(SELECT 1 FROM expired_recordings e WHERE e.session=r.session AND e.path=r.path)",
        params![room, id, original, path, copy.bytes, copy.source.frames],
    )?;
    if count != 1 {
        return Err("找不到已结束场次中的对应录像".into());
    }
    Ok(())
}
pub struct Record {
    pub trial: Option<trial::Review>,
    pub resources: Vec<orange_program::resources::Minute>,
    pub unreadable_resources: u64,
    pub capture: CaptureSummary,
    pub answers: Vec<Answer>,
    pub answer_page: u64,
    pub replay_summary: replay::Summary,
    pub recording_runs: Vec<RecordingRun>,
    pub recordings: Vec<RecordingFile>,
    pub recording_marks: Vec<marks::Mark>,
    pub saved_clips: Vec<clips::Clip>,
    pub copies: Vec<Recovered>,
    pub viewing: Vec<orange_program::viewing::Observation>,
    pub rundown: Rundown,
    pub revision: i64,
    pub actor: String,
    pub mode: String,
    pub opening: String,
    pub lost: u64,
    pub outputs: Vec<Stats>,
    pub events: Vec<(String, String, String, String)>,
}
use orange_program::viewing::{Check, Observation};
const CHECKS: &str = "SELECT seq,strftime('%Y-%m-%d %H:%M:%f',at/1000.0,'unixepoch'),contents FROM viewer_checks WHERE session=?1";
fn observation(r: &rusqlite::Row<'_>) -> rusqlite::Result<Observation> {
    Ok(Observation {
        sequence: r.get(0)?,
        at_utc: r.get(1)?,
        generation: 1,
        member: None,
        check: serde_json::from_str(r.get_ref(2)?.as_str()?).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
    })
}
pub fn observe_viewer(
    dir: &Path,
    room: i64,
    session: &str,
    check: &Check,
    is_current: impl FnOnce() -> bool,
) -> Result<Observation> {
    if !check.valid() {
        return Err("无效的观看端记录".into());
    }
    let mut db = db(dir)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let ended: Option<i64> = tx.query_row(
        "SELECT ended FROM broadcasts WHERE id=?1 AND room_id=?2",
        params![session, room],
        |r| r.get(0),
    )?;
    let lookup = format!("{CHECKS} AND request_id=?2");
    if let Some(old) = tx
        .query_row(&lookup, params![session, check.request_id], observation)
        .optional()?
    {
        if old.check != *check {
            return Err("观看端记录编号冲突".into());
        }
        return Ok(old);
    }
    if ended.is_some() || !is_current() {
        return Err("发送连接已变化，请重新核验当前观看端".into());
    }
    let at = now();
    tx.execute(
        "INSERT INTO viewer_checks(session,target,request_id,at,contents) VALUES(?1,?2,?3,?4,?5)",
        params![
            session,
            check.destination,
            check.request_id,
            at,
            serde_json::to_string(check)?
        ],
    )?;
    event(
        &tx,
        session,
        at,
        &check.destination,
        "viewer_check",
        &format!(
            "{} · {} · #{}",
            check.receiver.label(),
            check.result(),
            check.connection
        ),
    )?;
    let saved = tx.query_row(&lookup, params![session, check.request_id], observation)?;
    connections::observe(&tx, session, &saved)?;
    tx.commit()?;
    Ok(saved)
}
/// Poll only the terminal journal entry, without reconciling other rooms.
pub fn end_reason(dir: &Path, id: &str) -> Result<Option<String>> {
    Ok(db(dir)?
        .query_row(
            "SELECT reason FROM broadcasts WHERE id=?1 AND ended IS NOT NULL",
            [id],
            |r| r.get(0),
        )
        .optional()?)
}
pub fn sessions(dir: &Path, room: i64) -> Result<Vec<Summary>> {
    let mut db = db(dir)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    reconcile(&tx, dir)?;
    tx.commit()?;
    Ok(db.prepare("SELECT id,title,strftime('%Y-%m-%d %H:%M:%S',started/1000,'unixepoch','localtime'),
        strftime('%Y-%m-%d %H:%M:%S',ended/1000,'unixepoch','localtime'),MAX(0,COALESCE(ended,?2)-started),reason
        FROM broadcasts WHERE room_id=?1 ORDER BY started DESC,rowid DESC LIMIT 100")?
        .query_map(params![room,now()],|r|Ok(Summary{id:r.get(0)?,title:r.get(1)?,start:r.get(2)?,end:r.get(3)?,duration_ms:r.get(4)?,reason:r.get(5)?}))?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}
// Native sessions before per-target layouts always sent 1280x720.
const TARGET_DETAILS: &str = "SELECT t.id,t.host,t.state,t.bytes,t.sending_ms,t.retries,
    COALESCE(c.canvas,CASE WHEN b.mode='native' THEN 'landscape' ELSE 'source' END),coalesce(p.platform,'custom'),x.transport,x.ca_sha256
    FROM broadcast_targets t JOIN broadcasts b ON b.id=t.session
    LEFT JOIN broadcast_canvases c ON c.session=t.session AND c.id=t.id
    LEFT JOIN broadcast_platforms p ON p.session=t.session AND p.id=t.id
    LEFT JOIN broadcast_transports x ON x.session=t.session AND x.id=t.id
    WHERE t.session=?1 ORDER BY t.id";

pub fn record(dir: &Path, room: i64, id: &str) -> Result<Record> {
    record_page(dir, room, id, 0)
}
pub fn record_page(dir: &Path, room: i64, id: &str, answer_page: u64) -> Result<Record> {
    let mut db = db(dir)?;
    let tx = db.transaction()?;
    let mut record = tx.query_row(
        "SELECT revision,actor,mode,opening,lost FROM broadcasts WHERE room_id=?1 AND id=?2",
        params![room, id],
        |r| {
            Ok(Record {
                trial: None,
                resources: vec![],
                unreadable_resources: 0,
                capture: CaptureSummary::default(),
                answers: vec![],
                answer_page,
                replay_summary: Default::default(),
                recording_runs: vec![],
                recordings: vec![],
                recording_marks: vec![],
                saved_clips: vec![],
                copies: vec![],
                viewing: vec![],
                rundown: Rundown::default(),
                revision: r.get(0)?,
                actor: r.get(1)?,
                mode: r.get(2)?,
                opening: r.get(3)?,
                lost: r.get(4)?,
                outputs: vec![],
                events: vec![],
            })
        },
    )?;
    let contents: Option<String> = tx
        .query_row(
            "SELECT contents FROM broadcast_rundowns WHERE session=?1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(contents) = contents {
        record.rundown = serde_json::from_str(&contents)?;
    }
    record.replay_summary = replay::summary(&tx, id)?;
    record.recording_marks = marks::load(&tx, id)?;
    record.saved_clips = clips::load(&tx, id)?;
    record.answers = answers::recent(&tx, id, answer_page)?;
    record.trial = trial::load(&tx, id, record.lost)?;
    (record.resources, record.unreadable_resources) = resources::recent(&tx, id)?;
    record.capture = CaptureSummary::read(&tx, id)?;
    record.viewing = tx
        .prepare(&format!("{CHECKS} ORDER BY seq DESC LIMIT 200"))?
        .query_map([id], observation)?
        .collect::<rusqlite::Result<_>>()?;
    each_recording_run(&tx, id, |run| {
        record.recording_runs.push(run);
        Ok(())
    })?;
    record.recordings=tx.prepare("SELECT path,canvas,bytes,duration_ms,complete,EXISTS(SELECT 1 FROM expired_recordings e WHERE e.session=r.session AND e.path=r.path),EXISTS(SELECT 1 FROM kept_recordings k WHERE k.session=r.session AND k.path=r.path) FROM local_recordings r WHERE session=?1 ORDER BY rowid")?
        .query_map([id],|row| Ok(RecordingFile{path:row.get(0)?,canvas:row.get(1)?,bytes:row.get(2)?,duration_ms:row.get(3)?,complete:row.get(4)?,expired:row.get(5)?,kept:row.get(6)?}))?
        .collect::<rusqlite::Result<_>>()?;
    record.copies=tx.prepare("SELECT original,path,bytes,frames FROM recording_copies WHERE session=?1 ORDER BY rowid")?
        .query_map([id],|row| Ok(Recovered{original:row.get(0)?,path:row.get(1)?,bytes:row.get(2)?,frames:row.get(3)?}))?
        .collect::<rusqlite::Result<_>>()?;
    record.outputs = tx
        .prepare(TARGET_DETAILS)?
        .query_map([id], |r| {
            Ok(Stats {
                connections: connections::Summary::default(),
                minutes: vec![],
                interruptions: vec![],
                id: r.get(0)?,
                host: r.get(1)?,
                state: r.get(2)?,
                bytes: r.get(3)?,
                sending_ms: r.get(4)?,
                retries: r.get(5)?,
                canvas: r.get(6)?,
                platform: r.get(7)?,
                transport: r.get(8)?,
                ca_sha256: r.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for stats in &mut record.outputs {
        timeline::load(&tx, id, stats)?;
        stats.connections = connections::load(&tx, id, &stats.id)?;
    }
    record.events = tx
        .prepare(
            "SELECT strftime('%H:%M:%f',at/1000.0,'unixepoch','localtime'),target,kind,detail
        FROM broadcast_events WHERE session=?1 ORDER BY seq DESC LIMIT 200",
        )?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(record)
}

/// Export a consistent read transaction as UTF-8 JSON lines, including the entire event log.
/// Room titles, scripts, platform paths, control tokens, dialogue and source credentials are omitted.
fn each_recording_run(
    tx: &Transaction<'_>,
    id: &str,
    mut visit: impl FnMut(RecordingRun) -> Result<()>,
) -> Result<()> {
    let mut stmt =
        tx.prepare("SELECT stats FROM recording_runs WHERE session=?1 ORDER BY number")?;
    let mut rows = stmt.query([id])?;
    while let Some(row) = rows.next()? {
        visit(serde_json::from_str(row.get_ref(0)?.as_str()?)?)?;
    }
    Ok(())
}
pub fn export(dir: &Path, room: i64, id: &str, out: &mut impl Write) -> Result<()> {
    let mut db = db(dir)?;
    let tx = db.transaction()?;
    let (revision,mode,start,end,reason,lost):(i64,String,i64,Option<i64>,String,i64)=tx.query_row(
        "SELECT revision,mode,started,ended,reason,lost FROM broadcasts WHERE room_id=?1 AND id=?2",params![room,id],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?)))?;
    let has_checks: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM output_connections WHERE session=?1 AND media_bytes>0 AND platform_seq IS NOT NULL)",
        [id],
        |r| r.get(0),
    )?;
    writeln!(
        out,
        "{}",
        serde_json::json!({"format":"orange-session-diagnostics","version":2,"session":id,"room":room,"revision":revision,
        "mode":mode,"started_ms":start,"ended_ms":end,"reason":reason,"dropped_observations":lost,"viewer_confirmation":if has_checks{"see_per_connection_observations"}else{"unverified"}})
    )?;
    let mut targets = tx.prepare(TARGET_DETAILS)?;
    let mut quality = tx.prepare(
        "SELECT skipped,peak,lagged,kbps,fps FROM broadcast_quality WHERE session=?1 AND id=?2",
    )?;
    let mut aliases = HashMap::new();
    let mut rows = targets.query([id])?;
    while let Some(r) = rows.next()? {
        let target = r.get::<_, String>(0)?;
        let alias = format!("output-{}", aliases.len() + 1);
        let stats=quality.query_row(params![id,target],|q|Ok(serde_json::json!({
            "skipped_frames":q.get::<_,u64>(0)?,"queue_peak":q.get::<_,u64>(1)?,"lagged_packets":q.get::<_,u64>(2)?,
            "last_media_kbps":q.get::<_,Option<u64>>(3)?,"last_video_fps":q.get::<_,Option<f64>>(4)?
        }))).optional()?;
        aliases.insert(target.clone(), alias.clone());
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"destination","id":alias,"quality":stats,
            "state":r.get::<_,String>(2)?,"media_bytes":r.get::<_,u64>(3)?,"sending_ms":r.get::<_,u64>(4)?,"retries":r.get::<_,u64>(5)?,"canvas":r.get::<_,String>(6)?,"platform":r.get::<_,String>(7)?,
            "transport":r.get::<_,Option<String>>(8)?})
        )?;
        timeline::export(&tx, id, &target, &alias, out)?;
        connections::export(&tx, id, &target, &alias, out)?;
    }
    answers::export(&tx, id, &aliases, out)?;
    replay::export(&tx, id, &aliases, out)?;
    trial::export(&tx, id, lost as u64, &aliases, out)?;
    resources::export(&tx, id, out)?;
    each_recording_run(&tx, id, |run| {
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"recording_run","stats":run})
        )?;
        Ok(())
    })?;
    let mut files=tx.prepare("SELECT path,canvas,bytes,duration_ms,complete,EXISTS(SELECT 1 FROM expired_recordings e WHERE e.session=r.session AND e.path=r.path),EXISTS(SELECT 1 FROM kept_recordings k WHERE k.session=r.session AND k.path=r.path) FROM local_recordings r WHERE session=?1 ORDER BY rowid")?;
    let mut rows = files.query([id])?;
    while let Some(f) = rows.next()? {
        let path = f.get::<_, String>(0)?;
        let container = match path.trim_end_matches(".part").rsplit('.').next() {
            Some("mp4") => "mp4",
            Some("flv") => "flv",
            _ => "unknown",
        };
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"recording","container":container,"canvas":f.get::<_,String>(1)?,"bytes":f.get::<_,u64>(2)?,"duration_ms":f.get::<_,u64>(3)?,"complete":f.get::<_,bool>(4)?,"expired":f.get::<_,bool>(5)?,"kept":f.get::<_,bool>(6)?})
        )?;
    }
    let mut checks = tx.prepare(&format!("{CHECKS} ORDER BY seq"))?;
    for check in checks.query_map([id], observation)? {
        let o = check?;
        let c = o.check;
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"viewer_check","sequence":o.sequence,"at_utc":o.at_utc,"destination":aliases.get(&c.destination),
                "receiver":c.receiver,"connection":c.connection,"picture":c.picture,"sound":c.sound})
        )?;
    }
    let mut events = tx.prepare(
        "SELECT seq,at,target,kind,detail FROM broadcast_events WHERE session=?1 ORDER BY seq",
    )?;
    let mut rows = events.query([id])?;
    while let Some(r) = rows.next()? {
        let kind = r.get::<_, String>(3)?;
        let detail = r.get::<_, String>(4)?;
        let mut row = serde_json::json!({"type":"event","sequence":r.get::<_,i64>(0)?,"at_ms":r.get::<_,i64>(1)?,
            "destination":aliases.get(&r.get::<_,String>(2)?),"kind":kind});
        if kind == "manual_reconnect" {
            if let Ok(connection) = detail.parse::<i64>()
                && connection > 0
            {
                row["connection"] = connection.into();
                row["detail"] = format!("手动重连 · 原连接 {connection}").into();
            }
        } else if kind == "publication_schedule" {
            if let Ok(item) =
                serde_json::from_str::<orange_program::end_timer::publication::Event>(&detail)
                && item.valid()
            {
                row["detail"] = item.description().into();
                row["publication_schedule"] = serde_json::to_value(item)?;
            } else {
                row["detail"] = "定时推流记录不可读".into();
            }
        } else if kind == "playlist" {
            if let Ok(item) =
                serde_json::from_str::<orange_program::scene::playlist::Event>(&detail)
                && item.valid()
            {
                row["detail"] = item.description().into();
                row["playlist"] = serde_json::to_value(item)?;
            } else {
                row["detail"] = "轮播记录不可读".into();
            }
        } else if kind == "auto_scene" {
            if let Ok(event) =
                serde_json::from_str::<orange_program::scene::automation::Event>(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["auto_scene"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "自动切场记录不可读".into();
            }
        } else if kind == "gesture_cue" {
            if let Ok(receipt) =
                serde_json::from_str::<orange_program::gesture::script::Receipt>(&detail)
                && receipt.valid()
            {
                row["detail"] = receipt.description().into();
                row["gesture_cue"] = serde_json::to_value(receipt)?;
            } else {
                row["detail"] = "节目动作记录不可读".into();
            }
        } else if kind == "presenter_gesture" {
            if let Ok(event) = serde_json::from_str::<orange_program::gesture::Event>(&detail)
                && event.valid()
                && event.end_48k.is_some()
            {
                row["detail"] = event.description().into();
                row["presenter_gesture"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "形象动作记录不可读".into();
            }
        } else if kind == "media_cue" {
            if let Ok(event) =
                serde_json::from_str::<orange_program::scene::media::cue::Event>(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["media_cue"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "素材定位记录不可读".into();
            }
        } else if kind == "picture_watch" {
            if let Ok(event) = serde_json::from_str::<orange_program::video::watch::Event>(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["picture_watch"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "画面提醒记录不可读".into();
            }
        } else if kind == "mix_loudness" {
            if let Ok(report) =
                serde_json::from_str::<orange_program::mix::loudness::Report>(&detail)
                && report.valid()
            {
                row["detail"] = report.description().into();
                row["mix_loudness"] = serde_json::to_value(report)?;
            } else {
                row["detail"] = "混音响度记录不可读".into();
            }
        } else if kind == "silence_watch" {
            if let Ok(event) = serde_json::from_str::<orange_program::mix::silence::Event>(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["silence_watch"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "无声提醒记录不可读".into();
            }
        } else if kind == "recording_recovery" {
            if let Ok(event) =
                serde_json::from_str::<orange_program::recording::split::RecoveryReport>(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["recording_recovery"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "录像续录记录不可读".into();
            }
        } else if kind == "mix_memory" {
            if let Ok(event) = serde_json::from_str::<orange_program::mix::memory::Receipt>(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["mix_memory"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "混音记忆记录不可读".into();
            }
        } else if kind == "output_mask" {
            if let Ok(e) = serde_json::from_str::<
                orange_program::scene::capture::curtain::regions::Event,
            >(&detail)
                && e.valid()
            {
                row["detail"] = e.description().into();
                row["output_mask"] = serde_json::to_value(e)?;
            } else {
                row["detail"] = "节目遮挡记录不可读".into();
            }
        } else if kind == "capture_hold" {
            if let Ok(e) = serde_json::from_str::<
                orange_program::scene::capture::curtain::hold::Event,
            >(&detail)
                && e.valid()
            {
                row["detail"] = e.description().into();
                row["capture_hold"] = serde_json::to_value(e)?;
            } else {
                row["detail"] = "采集定格记录不可读".into();
            }
        } else if kind == "capture_cover" {
            if let Ok(event) =
                serde_json::from_str::<orange_program::scene::capture::curtain::Event>(&detail)
            {
                row["detail"] = event.description().into();
                row["capture_cover"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "采集遮挡记录不可读".into();
            }
        } else if kind == "input_mute" {
            if let Ok(event) =
                serde_json::from_str::<orange_program::mix::input_mute::Event>(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["input_mute"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "输入静音记录不可读".into();
            }
        } else if kind == "media_fade" {
            if let Ok(event) =
                serde_json::from_str::<orange_program::mix::media_fade::Event>(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["media_fade"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "素材淡变记录不可读".into();
            }
        } else if kind == "placement" {
            if let Ok(event) = serde_json::from_str::<
                orange_program::scene::live_layers::placement::Event,
            >(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["placement"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "现场布局记录不可读".into();
            }
        } else if kind == "layer_mix" {
            if let Ok(event) =
                serde_json::from_str::<orange_program::scene::live_layers::Event>(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["layer_mix"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "现场图层记录不可读".into();
            }
        } else if kind == "slideshow" {
            if let Ok(event) =
                serde_json::from_str::<orange_program::scene::slideshow::Event>(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["slideshow"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "图片轮播记录不可读".into();
            }
        } else if kind == "scene_text" {
            if let Ok(event) =
                serde_json::from_str::<orange_program::scene::live_text::Event>(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["scene_text"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "播出文字记录不可读".into();
            }
        } else if kind == "scene_timer" {
            if let Ok(event) =
                serde_json::from_str::<orange_program::scene::timer::live::Event>(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["scene_timer"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "计时器记录不可读".into();
            }
        } else if kind == "recording_start" {
            if let Ok(event) =
                serde_json::from_str::<orange_program::end_timer::start::Event>(&detail)
                && event.valid()
            {
                row["detail"] = event.description().into();
                row["recording_start"] = serde_json::to_value(event)?;
            } else {
                row["detail"] = "开录定时记录不可读".into();
            }
        } else if kind == "recording_timer" {
            if let Ok(timer) =
                serde_json::from_str::<orange_program::end_timer::RecordingEvent>(&detail)
                && timer.valid()
            {
                row["detail"] = timer.description().into();
                row["recording_timer"] = serde_json::to_value(timer)?;
            } else {
                row["detail"] = "录像定时记录不可读".into();
            }
        } else if kind == "end_timer" {
            if let Ok(timer) = serde_json::from_str::<orange_program::end_timer::Event>(&detail)
                && timer.valid()
            {
                row["detail"] = timer.description().into();
                row["end_timer"] = serde_json::to_value(timer)?;
            } else {
                row["detail"] = "定时记录不可读".into();
            }
        } else if kind == "video_input" {
            // Do not copy raw JSON from the database into diagnostics.
            if let Ok(input) =
                serde_json::from_str::<orange_program::scene::capture::health::Event>(&detail)
                && input.valid_timing()
            {
                row["detail"] = input.description().into();
                row["video_input"] = serde_json::to_value(input)?;
            } else {
                row["detail"] = "采集记录不可读".into();
            }
        } else {
            row["detail"] = detail.into();
        }
        writeln!(out, "{row}")?;
    }
    out.flush()?;
    Ok(())
}

fn write_events(
    db: &mut Connection,
    id: &str,
    mut outputs: HashMap<String, Output>,
    rx: mpsc::Receiver<Work>,
    lost: &AtomicU64,
) -> Result<()> {
    let mut last_flush = Instant::now();
    loop {
        let wait = Duration::from_secs(2).saturating_sub(last_flush.elapsed());
        let work = match rx.recv_timeout(wait) {
            Ok(w) => Some(w),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(_) => Some(Work::End("worker_error".into())),
        };
        let at = now();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut confirmation = None;
        if let Some(Work::Entry(e)) = work {
            let target = e.target.as_deref().unwrap_or("");
            if let Some(o) = outputs.get_mut(target) {
                o.advance(e.at);
                let added = match (&e.connection, e.bytes) {
                    (Some(link), Some(bytes)) => link.save(&tx, id, target, e.elapsed, bytes)?,
                    _ => e.bytes.unwrap_or(0).saturating_sub(o.attempt),
                };
                o.timeline.observe(&tx, id, target, &e, added)?;
                o.progress.observe(&tx, id, target, &e, added)?;
                if let Some(state) = e.state {
                    if state == "connecting" {
                        o.attempt = 0;
                    }
                    if state == "retrying" {
                        o.retries += 1;
                    }
                    if state != o.state {
                        event(&tx, id, e.at, target, "output", &state)?;
                        o.state = state;
                    }
                }
                o.total += added;
                if let Some(value) = e.bytes
                    && value > o.attempt
                {
                    o.attempt = value;
                }
                if let Some(q) = e.quality {
                    tx.execute("INSERT INTO broadcast_quality(session,id,skipped,peak,lagged,kbps,fps) VALUES(?1,?2,?3,?4,?5,?6,?7)
                    ON CONFLICT(session,id) DO UPDATE SET skipped=MAX(skipped,excluded.skipped),peak=MAX(peak,excluded.peak),lagged=MAX(lagged,excluded.lagged),
                    kbps=COALESCE(excluded.kbps,kbps),fps=COALESCE(excluded.fps,fps)",
                    params![id,target,q.skipped,q.peak,q.lagged,q.kbps,q.fps])?;
                }
                o.save(&tx, id, target)?;
            }
            if let Some(answer) = e.answer {
                answer.save(&tx, id, e.at)?;
            }
            if let Some((kind, detail)) = e.note {
                event(&tx, id, e.at, target, &kind, &detail)?;
                if kind == "source" && matches!(detail.as_str(), "idle" | "failed") {
                    for (key, o) in &mut outputs {
                        o.progress.stop();
                        o.advance(e.at);
                        o.timeline.stop(
                            &tx,
                            id,
                            key,
                            e.elapsed,
                            timeline::Outcome::SourceStopped,
                        )?;
                        if o.state != "stopped" {
                            o.state = "waiting_source".into();
                        }
                        o.save(&tx, id, key)?;
                    }
                }
            }
        } else if let Some(Work::Resources(minute)) = work {
            resources::save(&tx, id, minute)?;
        } else if let Some(Work::RecordingRun(run)) = work {
            tx.execute("INSERT INTO recording_runs(session,number,stats) VALUES(?1,?2,?3) ON CONFLICT(session,number) DO UPDATE SET stats=excluded.stats",
                params![id,run.number,serde_json::to_string(&run)?])?;
        } else if let Some(Work::Recording(file)) = work {
            tx.execute("INSERT INTO local_recordings(session,path,canvas,bytes,duration_ms,complete) VALUES(?1,?2,?3,?4,?5,?6)
                ON CONFLICT(session,path) DO UPDATE SET bytes=excluded.bytes,duration_ms=excluded.duration_ms,complete=excluded.complete",
                params![id,file.path,file.canvas,file.bytes,file.duration_ms,file.complete])?;
            if file.expired {
                tx.execute(
                    "INSERT OR IGNORE INTO expired_recordings(session,path) VALUES(?1,?2)",
                    params![id, file.path],
                )?;
            }
        } else if let Some(Work::Kept(edit, path, reply)) = work {
            confirmation = Some((reply, retention::save(&tx, id, edit, &path)?));
        } else if let Some(Work::Bookmark(mark, reply)) = work {
            confirmation = Some((reply, marks::save(&tx, id, mark)?));
        } else if let Some(Work::Replay(clip, reply)) = work {
            confirmation = Some((reply, clips::save(&tx, id, clip)?));
        } else if let Some(Work::End(reason)) = work {
            for (key, o) in &mut outputs {
                o.advance(at);
                o.save(&tx, id, key)?;
            }
            tx.execute(
                "UPDATE broadcasts SET lost=?2,seen=?3 WHERE id=?1",
                params![id, lost.load(Ordering::Relaxed), at],
            )?;
            finish(&tx, id, at, &reason)?;
            tx.commit()?;
            return Ok(());
        }
        if last_flush.elapsed() >= Duration::from_secs(2) {
            tx.execute(
                "UPDATE broadcasts SET seen=?2,lost=?3 WHERE id=?1",
                params![id, at, lost.load(Ordering::Relaxed)],
            )?;
            for (key, o) in &mut outputs {
                o.advance(at);
                o.save(&tx, id, key)?;
            }
            last_flush = Instant::now();
        }
        tx.commit()?;
        if let Some((reply, accepted)) = confirmation {
            let _ = reply.try_send(accepted);
        }
    }
}

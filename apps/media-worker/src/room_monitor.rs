//! Restricted public programme snapshot for the Windows room overview.
//! The outer authenticated protocol checks the exact session ID.
use crate::{Room, monitor};
use orange_program::{
    mix::silence,
    room_monitor::{Alert, PicturePolicy, Signal},
    video::watch,
};
#[cfg(test)]
mod tests;
use orange_program::room_monitor::{FORMAT, Gate, Mode, Output, Recording, Report, Source, State};
use serde_json::{Value, json};

pub(crate) struct Scene {
    pub id: u64,
    pub version: u64,
    pub pending: bool,
    pub mask_pending: bool,
    pub minimum_sample: u64,
}

fn incidents(audio: silence::Status, video: watch::Status) -> Vec<Alert> {
    let mut out = Vec::new();
    for (bus, lane) in [
        (silence::Bus::Stream, audio.stream),
        (silence::Bus::Recording, audio.recording),
    ] {
        if matches!(
            lane.phase,
            silence::Phase::Alert | silence::Phase::Acknowledged
        ) {
            out.push(Alert {
                signal: Signal::Silence { bus },
                revision: audio.revision,
                incident: lane.incidents,
                elapsed_ms: lane.elapsed_ms,
                acknowledged: lane.phase == silence::Phase::Acknowledged,
            });
        }
    }
    for lane in video.lanes {
        if matches!(lane.phase, watch::Phase::Alert | watch::Phase::Acknowledged) {
            out.push(Alert {
                signal: Signal::Picture {
                    output: lane.output,
                    black: lane.black,
                },
                revision: video.revision,
                incident: lane.incidents,
                elapsed_ms: lane.elapsed_ms,
                acknowledged: lane.phase == watch::Phase::Acknowledged,
            });
        }
    }
    out
}

pub(crate) fn snapshot(
    room: &Room,
    room_id: i64,
    include_policy: bool,
    health: bool,
) -> Option<Value> {
    let spec = room
        .config
        .session
        .as_ref()
        .filter(|s| s.room_id == room_id)?;
    let mode = match room.config.mode() {
        "scene" => Mode::Scene,
        "native" => Mode::Actor,
        "test_pattern" => Mode::Signal,
        "external" => Mode::External,
        _ => return None,
    };
    let clean_only = room.config.clean_only_canvas();
    let frames = if room.config.generated() {
        monitor::overview_frames(clean_only)
    } else {
        Vec::new()
    };
    let raw = monitor::snapshot(false, None);
    if raw["session_id"] != spec.id {
        return None;
    }
    let source = match raw["source"].as_str() {
        Some("publishing") => Source::Publishing,
        Some("preparing") => Source::Preparing,
        Some("failed") => Source::Failed,
        _ => Source::Waiting,
    };
    let mut outputs = Vec::new();
    for target in &room.config.destinations {
        let slot = match target.id.as_str() {
            "output-1" => 1,
            "output-2" => 2,
            _ => return None,
        };
        let d = raw["destinations"]
            .as_array()?
            .iter()
            .find(|d| d["destination"] == target.id)?;
        let state = match d["state"].as_str() {
            _ if d["enabled"] == false => State::Disabled,
            Some("sending") => State::Sending,
            Some("connecting") => State::Connecting,
            Some("retrying") => State::Retrying,
            Some("stopped") => State::Stopped,
            _ => State::Pending,
        };
        let q = &d["quality"];
        outputs.push(Output {
            slot,
            canvas: target.canvas,
            platform: target.platform,
            state,
            connection: d["connection"].as_i64().unwrap_or(0),
            age_ms: d["progress_age_ms"].as_u64(),
            tracks: if health && state == State::Sending {
                d.get("tracks")
                    .and_then(|t| serde_json::from_value(t.clone()).ok())
            } else {
                None
            },
            retries: q["retries"].as_u64().unwrap_or(0),
            skipped: q["skipped_frames"].as_u64().unwrap_or(0),
            kbps: q["media_kbps"].as_u64(),
            fps: q["video_fps"].as_f64(),
        });
    }
    let rec = room.recorder.status();
    let recording = match rec["state"].as_str() {
        Some("recording") => Recording::Active,
        Some("waiting_keyframe") => Recording::Starting,
        Some("paused" | "pausing") => Recording::Paused,
        Some("finishing") => Recording::Closing,
        Some("failed") => Recording::Failed,
        _ => Recording::Off,
    };
    let scene = room.scenes.as_ref().and_then(|s| s.overview());
    let policy = PicturePolicy {
        clean_only,
        mask_pending: scene.as_ref().is_some_and(|s| s.mask_pending),
    };
    // Read visibility gates after copying frames. Never send a thumbnail
    // from before an acknowledged cover, cut, visibility edit or media seek.
    let gate = if room.local_standby {
        let s = room.standby.snapshot();
        Some(Gate {
            revision: s["revision"].as_u64()?,
            active: s["active"].as_bool()?,
            pending: s["pending"].as_bool()?,
            blocked: !s["blocked_by"].is_null(),
            fallback: s["fallback"] == true,
            sample_48k: s["sample_48k"].as_u64(),
        })
    } else {
        None
    };
    let alerts = (health && room.local_standby && room.config.mix.is_some())
        .then(|| incidents(room.mixer.silence_status(), room.picture_watch.snapshot()));
    let mut report = Report {
        format: FORMAT,
        room: room_id,
        session: spec.id.clone(),
        mode,
        source,
        scene: scene.as_ref().map(|s| s.id),
        scene_version: scene.as_ref().map(|s| s.version),
        scene_pending: scene.as_ref().is_some_and(|s| s.pending),
        minimum_sample: scene.as_ref().map_or(0, |s| s.minimum_sample),
        picture_policy: Some(policy),
        alerts,
        gate,
        outputs,
        recording,
        duration_ms: rec["duration_ms"].as_u64().unwrap_or(0),
        frames: Vec::new(),
    };
    if let Some(mut alerts) = report.alerts.take() {
        alerts.retain(|a| a.current(&report, 0));
        report.alerts = Some(alerts);
    }
    let now = monitor::unix_ms();
    report.frames = frames
        .into_iter()
        .filter(|v| report.accepts(v, now))
        .collect();
    // Always filter with the current policy, even for clients that do not
    // understand the optional status fields.
    if !include_policy {
        report.picture_policy = None;
    }
    report.matches(room_id, &spec.id).then(|| json!(report))
}

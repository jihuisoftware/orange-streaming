use base64::Engine as _;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

mod answers;
mod delivery;
pub use delivery::Delivery;
mod ingest;
use orange_program::{canvas::Canvas, monitor_feed::Tap};

/// Private pictures never enter the supervisor map or event stream. There
/// is a single replaceable recording slot with a short explicit request.
struct Comparison {
    canvas: Canvas,
    tap: Tap,
    until: Instant,
    picture: Option<Value>,
}

struct Monitor {
    origin: Instant,
    ingest: ingest::Traffic,
    outgoing_pictures: Arc<Mutex<BTreeMap<orange_program::canvas::Canvas, Value>>>,
    remote_canvases: Vec<orange_program::canvas::Canvas>,
    history: Option<orange_sessions::Reporter>,
    session: Option<String>,
    resources: Option<orange_program::resources::Minute>,
    preview_until: Option<Instant>,
    overview_until: Option<Instant>,
    comparison: Option<Comparison>,
    pictures: BTreeMap<orange_program::canvas::Canvas, Value>,
    mode: String,
    programme: Value,
    cue: Value,
    answers: answers::Tracker,
    source_error: Value,
    source: String,
    outputs: BTreeMap<String, Value>,
    send_progress: BTreeMap<String, Arc<Delivery>>,
    events: mpsc::SyncSender<Value>,
}

static MONITOR: OnceLock<Mutex<Monitor>> = OnceLock::new();

pub fn init<'a>(
    ids: impl Iterator<Item = &'a str>,
    session: Option<String>,
    history: Option<orange_sessions::Reporter>,
    enabled: bool,
) {
    let (events, incoming) = mpsc::sync_channel::<Value>(128);
    let outgoing_pictures = Arc::new(Mutex::new(BTreeMap::new()));
    let private = Arc::clone(&outgoing_pictures);
    std::thread::spawn(move || {
        for event in incoming {
            let mut out = io::stdout().lock();
            if writeln!(out, "{event}").is_err() {
                return;
            }
            // Pictures use two replaceable slots, separate from the event queue.
            // Release their lock before touching the potentially stalled pipe.
            let frames = std::mem::take(&mut *private.lock().expect("supervisor pictures"));
            for frame in frames.into_values() {
                if writeln!(out, "{{\"supervised_preview\":{frame}}}").is_err() {
                    return;
                }
            }
            if out.flush().is_err() {
                return;
            }
        }
    });
    let outputs = ids
        .map(|id| {
            (
                id.to_owned(),
                json!({"destination":id,"enabled":enabled,"state":if enabled{"waiting_source"}else{"stopped"},"media_bytes":0}),
            )
        })
        .collect();
    assert!(
        MONITOR
            .set(Mutex::new(Monitor {
                origin: history
                    .as_ref()
                    .map_or_else(Instant::now, orange_sessions::Reporter::origin),
                ingest: Default::default(),
                remote_canvases: Vec::new(),
                outgoing_pictures,
                history,
                session,
                resources: None,
                preview_until: None,
                overview_until: None,
                comparison: None,
                pictures: BTreeMap::new(),
                mode: "external".into(),
                programme: Value::Null,
                cue: Value::Null,
                answers: Default::default(),
                source_error: Value::Null,
                source: "idle".into(),
                outputs,
                send_progress: BTreeMap::new(),
                events
            }))
            .is_ok()
    );
}

pub fn input_video(health: crate::ingest::video::Health, picture: Option<&[u8]>) {
    if let Some(state) = MONITOR.get() {
        let mut monitor = state.lock().expect("initialized monitor");
        monitor.ingest.integrity = health;
        if let Some(data) = picture {
            monitor.ingest.packet(true, Instant::now(), data);
        }
    }
}

pub fn input_audio(payload: &[u8]) {
    if let Some(state) = MONITOR.get() {
        state
            .lock()
            .expect("monitor lock")
            .ingest
            .packet(false, Instant::now(), payload);
    }
}
pub fn origin() -> Instant {
    MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock")
        .origin
}
pub fn report(event: Value) {
    report_inner(event, None);
}
pub fn sending(event: Value, delivery: &Arc<Delivery>) {
    report_inner(event, Some(delivery));
}
pub fn track_event(id: &str, connection: i64, state: &str) {
    let m = MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock");
    if let Some(history) = &m.history {
        history.observe(&json!({"destination":id,"track_event":state,"link_number":connection}));
    }
}
fn report_inner(mut event: Value, delivery: Option<&Arc<Delivery>>) {
    let mut monitor = MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock");
    if let Some(state) = event["source"].as_str() {
        if monitor.mode == "external" {
            match state {
                "publishing" => monitor.ingest.connected(Instant::now()),
                "idle" => monitor.ingest.closed(event["ingest_end"].as_str()),
                _ => {}
            }
        }
        monitor.source = state.to_owned();
        monitor.source_error = event["source_error"].clone();
        if matches!(state, "idle" | "failed") {
            monitor.send_progress.clear();
            for output in monitor.outputs.values_mut() {
                output["state"] = if output["enabled"] == true {
                    "waiting_source"
                } else {
                    "stopped"
                }
                .into();
            }
        }
    }
    if event["ingest_connection"] == "closed"
        && let Some(kind) = event["error_kind"].as_str()
    {
        monitor.ingest.failure(kind);
    }
    if let Some(mode) = event["mode"].as_str() {
        monitor.mode = mode.to_owned();
    }
    if let Some(programme) = event.get("programme") {
        monitor.programme = programme.clone();
    }
    // Surface short failures even when both transitions fall between fps samples.
    if let Some(update) = event.get("encoder_event")
        && let Some(items) = monitor
            .programme
            .get_mut("encoder_health")
            .and_then(Value::as_array_mut)
        && let Some(item) = items
            .iter_mut()
            .find(|x| x["canvas"] == update["canvas"] && x["role"] == update["role"])
    {
        *item = update.clone();
    }
    monitor.answers.observe(&event);
    if let Some(cue) = event.get("cue")
        && cue["generation"].as_u64() >= monitor.cue["generation"].as_u64()
    {
        let new_turn = cue["generation"] != monitor.cue["generation"];
        if new_turn {
            monitor.cue = cue.clone();
        } else if let Some(fields) = cue.as_object() {
            for (key, value) in fields {
                monitor.cue[key] = value.clone();
            }
        }
    }
    if let Some(id) = event["programme_silence"]["generation"].as_u64()
        && monitor.cue["generation"] == id
        && monitor.cue["state"] == "cancelled"
    {
        monitor.cue["silenced"] = true.into();
        monitor.cue["silenced_sample_48k"] = event["programme_silence"]["sample_48k"].clone();
        monitor.cue["stop_us"] = event["programme_silence"]["stop_us"].clone();
        monitor.cue["release_samples"] = event["programme_silence"]["release_samples"].clone();
        monitor.cue["had_audio"] = event["programme_silence"]["had_audio"].clone();
    }
    let idle = monitor.source == "idle";
    if let Some(id) = event["destination"].as_str() {
        if event["state"] == "sending"
            && event["media_bytes"].as_u64().is_some_and(|n| n > 0)
            && let Some(sent) = delivery
            && event["connection"] == sent.id
        {
            monitor
                .send_progress
                .insert(id.to_owned(), Arc::clone(sent));
        } else if event["state"].is_string()
            || event["enabled"] == false
            || monitor
                .send_progress
                .get(id)
                .is_some_and(|sent| event["completed_connection"] == sent.id)
        {
            monitor.send_progress.remove(id);
        }
    }
    if let Some(output) = event["destination"]
        .as_str()
        .and_then(|id| monitor.outputs.get_mut(id))
    {
        if event.get("state").is_some()
            && (event["state"] != "sending" || output["connection"] != event["connection"])
        {
            output.as_object_mut().unwrap().remove("viewing");
            output.as_object_mut().unwrap().remove("media_runs");
            output.as_object_mut().unwrap().remove("connection");
        }
        for (key, value) in event.as_object().expect("event object") {
            // A retired interval belongs in history only.
            if key != "retired_runs" && key != "final_runs" {
                output[key] = value.clone();
            }
        }
        if event["state"].is_string() && event.get("error_kind").is_none() {
            output.as_object_mut().unwrap().remove("error_kind");
        }
        if idle && event["enabled"].is_boolean() {
            output["state"] = if event["enabled"] == true {
                "waiting_source"
            } else {
                "stopped"
            }
            .into();
        }
    }
    // Console capture is best effort. A stalled/closed UI pipe cannot stall a stream.
    if let Some(history) = &monitor.history {
        history.observe(&event);
        if let Some(end) = event.get("ingest_end") {
            history.observe(&json!({"ingest_end":end}));
            let h = monitor.ingest.integrity;
            if h.corrected != 0 || h.discarded != 0 {
                history.observe(&json!({"ingest_integrity":{"corrected":h.corrected,
                    "discarded":h.discarded,"malformed":h.malformed}}));
            }
        }
    }
    // Live operators may inspect the answer in the authenticated snapshot. Keep text out of logs.
    if let Some(cue) = event.get_mut("cue").and_then(Value::as_object_mut) {
        cue.remove("utterance");
        cue.remove("material_refs");
        cue.remove("picked_slots");
        cue.remove("guide");
        cue.remove("guide_id");
        cue.remove("draft");
    }
    let _ = monitor.events.try_send(event);
}
fn tracks(
    output: &Value,
    delivery: Option<&Arc<Delivery>>,
    now: Instant,
) -> Option<orange_program::viewing::Tracks> {
    let sent = delivery?;
    (output["state"] == "sending" && output["enabled"] == true && output["connection"] == sent.id)
        .then(|| sent.tracks(now))
}

fn current(output: &Value, progress: Option<&Arc<Delivery>>, now: Instant) -> Option<i64> {
    orange_program::viewing::current_connection(
        output["enabled"] == true,
        output["state"].as_str()?,
        output["connection"].as_i64()?,
        tracks(output, progress, now).and_then(|t| t.latest_ms()),
    )
}

pub fn connection_is_sending(id: &str, connection: i64) -> bool {
    let m = MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock");
    m.outputs
        .get(id)
        .and_then(|o| current(o, m.send_progress.get(id), Instant::now()))
        == Some(connection)
}
pub fn viewed(observation: &orange_program::viewing::Observation) {
    let mut m = MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock");
    if let Some(o) = m.outputs.get_mut(&observation.check.destination)
        && o["state"] == "sending"
        && o["connection"] == observation.check.connection
    {
        if !o["viewing"].is_array() {
            o["viewing"] = json!([]);
        }
        let list = o["viewing"].as_array_mut().unwrap();
        let saved = json!(observation);
        if let Some(old) = list
            .iter_mut()
            .find(|v| v["check"]["receiver"] == saved["check"]["receiver"])
        {
            if old["sequence"].as_i64().unwrap_or(0) <= observation.sequence {
                *old = saved;
            }
        } else {
            list.push(saved);
        }
    }
}

pub fn resources(value: orange_program::resources::Minute) {
    MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock")
        .resources = Some(value);
}
pub fn snapshot(preview: bool, canvas: Option<orange_program::canvas::Canvas>) -> Value {
    let mut m = MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock");
    if preview {
        m.preview_until = Some(Instant::now() + Duration::from_secs(2));
    }
    let history = m.history.as_ref().map(|r| {
        let (online, lost) = r.status();
        json!({"online":online,"lost":lost})
    });
    let picture = preview
        .then(|| match canvas {
            Some(selected) => m.pictures.get(&selected),
            None => m.pictures.values().next(),
        })
        .flatten()
        .filter(|p| {
            p["captured_ms"]
                .as_u64()
                .and_then(|t| unix_ms().checked_sub(t))
                .is_some_and(|ms| ms < orange_program::team::PREVIEW_FRESH_MS)
        });
    let now = Instant::now();
    let destinations: Vec<_> = m
        .outputs
        .iter()
        .map(|(id, output)| {
            let mut out = output.clone();
            if let Some(t) = tracks(output, m.send_progress.get(id), now) {
                out["progress_age_ms"] = json!(t.latest_ms());
                out["tracks"] = json!(t);
            }
            out
        })
        .collect();
    json!({"session_id":m.session,"history":history,"resources":m.resources,"ingest":(m.mode=="external").then(||m.ingest.snapshot(Instant::now())),"source":m.source,"mode":m.mode,"source_error":m.source_error,"programme":m.programme,"cue":m.cue,"preview":picture,"destinations":destinations})
}

/// A short-lived, low-rate request for the public canvases only. Do not
/// turn on the separate clean-recording comparison or an audio monitor.
pub(crate) fn overview_frames() -> Vec<orange_program::room_monitor::Frame> {
    let mut m = MONITOR.get().expect("initialized monitor").lock().unwrap();
    m.overview_until = Some(Instant::now() + Duration::from_secs(2));
    m.pictures
        .values()
        .filter_map(|v| serde_json::from_value(v.clone()).ok())
        .collect()
}

pub(crate) fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn supervised_previews(canvases: Vec<orange_program::canvas::Canvas>) {
    let mut m = MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock");
    {
        let mut outgoing = m.outgoing_pictures.lock().expect("supervisor pictures");
        outgoing.clear();
        for canvas in &canvases {
            if let Some(frame) = m.pictures.get(canvas) {
                outgoing.insert(*canvas, frame.clone());
            }
        }
    }
    m.remote_canvases = canvases;
}
pub fn preview_frame(
    sample: u64,
    rgba: &[u8],
    canvas: orange_program::canvas::Canvas,
    (width, height): (u32, u32),
) {
    preview_pair(sample, rgba, canvas, (width, height), None);
}

/// Only return the clean picture that belongs to the public sample from
/// this very poll. Missing, expired or mismatched frames yield no picture.
pub fn compare(canvas: Canvas, tap: Tap, sample: Option<u64>) -> Option<Value> {
    let now = Instant::now();
    let mut m = MONITOR.get()?.lock().ok()?;
    let slot = &mut m.comparison;
    if slot
        .as_ref()
        .is_none_or(|c| c.until <= now || c.canvas != canvas || c.tap != tap)
    {
        *slot = Some(Comparison {
            canvas,
            tap,
            until: now + Duration::from_secs(2),
            picture: None,
        });
        return None;
    }
    let current = slot.as_mut()?;
    current.until = now + Duration::from_secs(2);
    let frame = current.picture.as_ref()?;
    (frame["sample_48k"].as_u64()? == sample?).then(|| frame.clone())
}

pub fn preview_pair(
    sample: u64,
    rgba: &[u8],
    canvas: Canvas,
    (width, height): (u32, u32),
    recording: Option<(Tap, &[u8])>,
) {
    let monitor = MONITOR.get().expect("initialized monitor");
    let captured = unix_ms();
    let requested = {
        let mut m = monitor.lock().expect("monitor lock");
        if m.comparison.as_ref().is_some_and(|c| {
            c.until <= Instant::now()
                || (c.canvas == canvas && recording.is_none_or(|(tap, _)| c.tap != tap))
        }) {
            m.comparison = None;
        }
        let now = Instant::now();
        if !m.preview_until.is_some_and(|t| t > now) {
            let interval = if m.remote_canvases.contains(&canvas) {
                400
            } else if m.overview_until.is_some_and(|t| t > now) {
                orange_program::room_monitor::REFRESH_MS
            } else {
                return;
            };
            if m.pictures
                .get(&canvas)
                .and_then(|p| p["captured_ms"].as_u64())
                .and_then(|previous| captured.checked_sub(previous))
                .is_some_and(|age| age < interval)
            {
                return;
            }
        }
        m.comparison
            .as_ref()
            .is_some_and(|slot| slot.canvas == canvas)
    };
    let picture = |data: &[u8]| {
        thumbnail(data, width, height).map(|bytes| {
            json!({
                "canvas":canvas,"sample_48k":sample,"captured_ms":captured,
                "jpeg":base64::engine::general_purpose::STANDARD.encode(bytes)
            })
        })
    };
    if let Some(public) = picture(rgba) {
        let clean = recording.filter(|_| requested).and_then(|(tap, data)| {
            let mut frame = picture(data)?;
            frame["tap"] = json!(tap);
            Some((tap, frame))
        });
        let mut m = monitor.lock().expect("monitor lock");
        m.pictures.insert(canvas, public);
        if let Some(slot) = &mut m.comparison
            && slot.canvas == canvas
        {
            slot.picture = clean
                .filter(|(tap, _)| *tap == slot.tap)
                .map(|(_, frame)| frame);
        }
    }
}
pub fn thumbnail(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let (w, h) = if width > height {
        (320, 180)
    } else {
        (180, 320)
    };
    if rgba.len() != (width * height * 4) as usize {
        return None;
    }
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let i = (((y * height / h) * width + x * width / w) * 4) as usize;
            rgb.extend_from_slice(&rgba[i..i + 3]);
        }
    }
    let mut jpeg = Vec::new();
    if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 65)
        .encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
        .is_ok()
        && jpeg.len() < 48 * 1024
    {
        Some(jpeg)
    } else {
        None
    }
}

/// Count one active picture per canvas, regardless of the number of publishers.
pub(crate) fn sending_canvas(destinations: &[crate::config::Destination], canvas: Canvas) -> bool {
    let monitor = MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock");
    let now = Instant::now();
    destinations
        .iter()
        .filter(|d| d.canvas.unwrap_or_default() == canvas)
        .any(|d| {
            monitor.outputs.get(&d.id).is_some_and(|output| {
                current(output, monitor.send_progress.get(&d.id), now).is_some()
            })
        })
}

pub fn has_sending_target() -> bool {
    MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock")
        .outputs
        .values()
        .any(|v| v["enabled"] == true && v["state"] == "sending")
}

pub fn team_answers() -> (
    Vec<orange_program::team::answers::Report>,
    Vec<orange_program::team::answers::Silence>,
) {
    let m = MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock");
    (m.answers.recent(), m.answers.stops())
}
pub fn cue_generation() -> u64 {
    let m = MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock");
    m.cue["generation"].as_u64().unwrap_or(0)
}
pub fn full_screen_renderer() -> Option<u32> {
    let m = MONITOR.get()?.lock().ok()?;
    if m.source != "publishing" || m.programme["rendering"] != true {
        return None;
    }
    u32::try_from(m.programme["renderer_pid"].as_u64()?)
        .ok()
        .filter(|&pid| pid != 0)
}
pub fn accepts_native_cues() -> bool {
    let m = MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock");
    m.source == "publishing" && m.programme["rendering"] != false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observations_and_questions_require_fresh_bytes_on_the_same_connection() {
        let at = Instant::now();
        let progress = Arc::new(Delivery::new(8, at));
        progress.sent(true, at);
        let mut output = json!({"enabled":true,"state":"sending","connection":8});
        let check = |o: &Value, ms| current(o, Some(&progress), at + Duration::from_millis(ms));
        assert_eq!(current(&output, None, at), None);
        assert_eq!(check(&output, 3000), Some(8));
        assert_eq!(check(&output, 3001), None);
        output["enabled"] = false.into();
        assert_eq!(check(&output, 0), None);
        output["enabled"] = true.into();
        output["state"] = "retrying".into();
        assert_eq!(check(&output, 0), None);
        output["state"] = "sending".into();
        output["connection"] = 9.into();
        assert_eq!(tracks(&output, Some(&progress), at), None);
        assert_eq!(check(&output, 1), None);
        let next = Arc::new(Delivery::new(9, at));
        next.sent(true, at);
        assert_eq!(current(&output, Some(&next), at), Some(9));
    }
}

//! Bounded programme-only data for the local Windows room overview.
//! No editable content, device names, paths, chat or destination URLs.
use crate::{canvas::Canvas, output::Platform};
use serde::{Deserialize, Serialize};
mod health;
pub use health::{Alert, Signal};

pub const FORMAT: u8 = 1;
pub const REFRESH_MS: u64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Scene,
    Actor,
    Signal,
    External,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Waiting,
    Preparing,
    Publishing,
    Failed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Disabled,
    Connecting,
    Sending,
    Retrying,
    Pending,
    Stopped,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Recording {
    Off,
    Starting,
    Active,
    Paused,
    Closing,
    Failed,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gate {
    pub revision: u64,
    pub active: bool,
    pub pending: bool,
    pub blocked: bool,
    pub fallback: bool,
    pub sample_48k: Option<u64>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub slot: u8,
    pub canvas: Option<Canvas>,
    pub platform: Platform,
    pub state: State,
    pub connection: i64,
    pub age_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracks: Option<crate::viewing::Tracks>,
    pub retries: u64,
    pub skipped: u64,
    pub kbps: Option<u64>,
    pub fps: Option<f64>,
}
impl Output {
    pub fn sending(&self, elapsed_ms: u64) -> bool {
        self.state == State::Sending
            && crate::viewing::current_connection(
                true,
                "sending",
                self.connection,
                self.age_ms.map(|v| v.saturating_add(elapsed_ms)),
            )
            .is_some()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub canvas: Canvas,
    pub captured_ms: u64,
    pub sample_48k: u64,
    pub jpeg: String,
}

/// Requested explicitly so earlier overview clients can still parse a
/// filtered report. A new client treats an absent policy as status only.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PicturePolicy {
    pub clean_only: Option<Canvas>,
    pub mask_pending: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub format: u8,
    pub room: i64,
    pub session: String,
    pub mode: Mode,
    pub source: Source,
    pub scene: Option<u64>,
    pub scene_version: Option<u64>,
    pub scene_pending: bool,
    pub minimum_sample: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_policy: Option<PicturePolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alerts: Option<Vec<Alert>>,
    pub gate: Option<Gate>,
    pub outputs: Vec<Output>,
    pub recording: Recording,
    pub duration_ms: u64,
    pub frames: Vec<Frame>,
}
impl Report {
    pub fn matches(&self, room: i64, session: &str) -> bool {
        self.format == FORMAT
            && self.room == room
            && self.session == session
            && self.outputs.len() <= 2
            && self.valid_health()
            && self.outputs.iter().all(|d| (1..=2).contains(&d.slot))
            && self.outputs.windows(2).all(|a| a[0].slot != a[1].slot)
            && self.frames.len() <= 2
            && self.frames.windows(2).all(|a| a[0].canvas != a[1].canvas)
            && (self.mode == Mode::External) == self.gate.is_none()
            && (self.mode == Mode::Scene) == self.scene_version.is_some()
    }
    pub fn accepts(&self, p: &Frame, now: u64) -> bool {
        self.source == Source::Publishing
            && self.mode != Mode::External
            && self
                .picture_policy
                .is_some_and(|v| !v.mask_pending && v.clean_only != Some(p.canvas))
            && self.gate.is_some_and(|g| {
                !g.pending
                    && (!g.active || g.sample_48k.is_some())
                    && g.sample_48k.is_none_or(|v| p.sample_48k >= v)
            })
            && p.sample_48k >= self.minimum_sample
            && now
                .checked_sub(p.captured_ms)
                .is_some_and(|v| v < crate::team::PREVIEW_FRESH_MS)
            && p.jpeg.len() <= 65536
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn example() -> Report {
        Report {
            format: FORMAT,
            room: 1,
            session: "test".into(),
            mode: Mode::Scene,
            source: Source::Publishing,
            scene: Some(3),
            scene_version: Some(1),
            scene_pending: false,
            minimum_sample: 48000,
            picture_policy: Some(PicturePolicy::default()),
            alerts: None,
            gate: Some(Gate {
                active: false,
                pending: false,
                blocked: false,
                fallback: false,
                revision: 3,
                sample_48k: Some(46080),
            }),
            outputs: Vec::new(),
            recording: Recording::Active,
            duration_ms: 7000,
            frames: Vec::new(),
        }
    }
    fn picture() -> Frame {
        Frame {
            canvas: Canvas::Landscape,
            captured_ms: 5000,
            sample_48k: 48000,
            jpeg: "test".into(),
        }
    }
    #[test]
    fn room_monitor_tickets_and_stream_state_cannot_cross_rooms_or_sessions() {
        let mut r = example();
        assert!(r.matches(1, "test"));
        assert!(!r.matches(1, "prior") && !r.matches(2, "test"));
        r.frames.push(picture());
        r.frames.push(picture());
        assert!(!r.matches(1, "test"));
        r.frames[1].canvas = Canvas::Portrait;
        assert!(r.matches(1, "test"));
        let mut d = Output {
            slot: 1,
            canvas: Some(Canvas::Landscape),
            platform: Platform::Custom,
            state: State::Sending,
            connection: 5,
            age_ms: Some(5),
            tracks: None,
            retries: 1,
            skipped: 0,
            kbps: Some(1200),
            fps: Some(25.),
        };
        assert!(d.sending(0) && !d.sending(u64::MAX));
        d.state = State::Retrying;
        assert!(!d.sending(0));
        r.outputs = vec![d, d];
        assert!(!r.matches(1, "test"));
        r.outputs[1].slot = 2;
        assert!(r.matches(1, "test"));
        r.mode = Mode::External;
        assert!(!r.matches(1, "test"));
        r.scene_version = None;
        r.gate = None;
        assert!(!r.accepts(&picture(), 5000));
        let mut v = serde_json::to_value(r).unwrap();
        v["cue"] = serde_json::json!({"draft":"not a monitor field"});
        assert!(serde_json::from_value::<Report>(v).is_err());
    }
    #[test]
    fn room_monitor_withholds_private_pending_and_legacy_pictures_but_keeps_status() {
        let mut r = example();
        let mut image = picture();
        r.picture_policy = Some(PicturePolicy {
            clean_only: Some(Canvas::Landscape),
            mask_pending: false,
        });
        assert!(!r.accepts(&image, 5000));
        image.canvas = Canvas::Portrait;
        assert!(r.accepts(&image, 5000));
        r.picture_policy.as_mut().unwrap().mask_pending = true;
        assert!(!r.accepts(&image, 5000));
        r.picture_policy = None;
        let raw = serde_json::to_value(&r).unwrap();
        assert!(raw.get("picture_policy").is_none());
        let old: Report = serde_json::from_value(raw).unwrap();
        assert!(old.matches(1, "test"));
        assert!(!old.accepts(&image, 5000));
    }

    #[test]
    fn room_monitor_rejects_stale_pre_cover_pre_cut_and_oversized_pictures() {
        let mut r = example();
        let mut p = picture();
        assert!(r.accepts(&p, 5000));
        assert!(!r.accepts(&p, 4999) && !r.accepts(&p, 5000 + crate::team::PREVIEW_FRESH_MS));
        p.sample_48k -= 1;
        assert!(!r.accepts(&p, 5000));
        p.sample_48k += 1;
        r.gate.as_mut().unwrap().pending = true;
        assert!(!r.accepts(&p, 5000));
        r.gate.as_mut().unwrap().pending = false;
        r.gate.as_mut().unwrap().sample_48k = Some(49920);
        assert!(!r.accepts(&p, 5000));
        p.sample_48k = 49920;
        assert!(r.accepts(&p, 5000));
        r.source = Source::Failed;
        assert!(!r.accepts(&p, 5000));
        r.source = Source::Publishing;
        p.jpeg = "a".repeat(65537);
        assert!(!r.accepts(&p, 5000));
    }
}

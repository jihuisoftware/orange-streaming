//! Only counts accepted media. Never expose upstream metadata, keys or peer data.
use super::*;

#[derive(Default)]
pub(super) struct Traffic {
    opened: u64,
    start: Option<Instant>,
    video: u64,
    audio: u64,
    keys: u64,
    pub integrity: crate::ingest::video::Health,
    bytes: u64,
    last_video: Option<Instant>,
    last_audio: Option<Instant>,
    last_error: Option<&'static str>,
    end: Option<&'static str>,
}

impl Traffic {
    pub fn connected(&mut self, at: Instant) {
        *self = Self {
            opened: self.opened.saturating_add(1),
            start: Some(at),
            ..Self::default()
        };
    }
    pub fn closed(&mut self, reason: Option<&str>) {
        self.start = None;
        self.end = match reason {
            Some("publisher") => Some("publisher"),
            Some("operator") => Some("operator"),
            Some("eof") => Some("eof"),
            Some("error") => Some("error"),
            _ => None,
        };
    }
    pub fn failure(&mut self, kind: &str) {
        if self.start.is_none() {
            self.last_error = match kind {
                "PermissionDenied" => Some("rejected"),
                "InvalidData" => Some("unsupported"),
                "TimedOut" => Some("timeout"),
                _ => None,
            };
        }
    }
    pub fn packet(&mut self, video: bool, at: Instant, payload: &[u8]) {
        if self.start.is_none() || payload.get(1) != Some(&1) {
            return;
        }
        self.bytes = self.bytes.saturating_add(payload.len() as u64);
        if video {
            self.video += 1;
            self.keys += u64::from(payload[0] == 0x17);
            self.last_video = Some(at);
        } else {
            self.audio += 1;
            self.last_audio = Some(at);
        }
    }
    pub fn snapshot(&self, now: Instant) -> Value {
        let age =
            |at: Option<Instant>| at.map(|t| now.saturating_duration_since(t).as_millis() as u64);
        json!({"connections":self.opened,"elapsed_ms":age(self.start),"error":self.last_error,"end":self.end,
            "video_packets":self.video,"audio_packets":self.audio,"keyframes":self.keys,
            "video_ready":self.integrity.ready,"video_generation":self.integrity.generation,
            "video_tag_corrections":self.integrity.corrected,"discarded_video_packets":self.integrity.discarded,
            "malformed_video_packets":self.integrity.malformed,
            "bytes":self.bytes,"video_age_ms":age(self.last_video),"audio_age_ms":age(self.last_audio)})
    }
}
#[test]
fn headers_are_not_progress_and_reconnects_have_fresh_counters() {
    let now = Instant::now();
    let mut t = Traffic::default();
    t.failure("PermissionDenied");
    assert_eq!(t.snapshot(now)["error"], "rejected");
    t.connected(now);
    t.packet(true, now, &[0x17, 0, 0, 0, 0]);
    t.packet(false, now, &[0xaf, 0, 0]);
    assert_eq!(t.snapshot(now)["bytes"], 0);
    t.packet(true, now, &[0x17, 1, 0, 0, 0]);
    t.packet(false, now, &[0xaf, 1, 0]);
    t.failure("PermissionDenied");
    let v = t.snapshot(now + Duration::from_secs(4));
    assert_eq!(v["bytes"], 8);
    assert_eq!(v["keyframes"], 1);
    assert_eq!(v["video_age_ms"], 4000);
    assert!(v["error"].is_null());
    t.closed(Some("publisher"));
    assert_eq!(t.snapshot(now)["end"], "publisher");
    t.connected(now);
    assert!(t.snapshot(now)["end"].is_null());
    assert_eq!(t.snapshot(now)["connections"], 2);
    assert_eq!(t.snapshot(now)["video_packets"], 0);
    assert!(t.snapshot(now)["audio_age_ms"].is_null());
}

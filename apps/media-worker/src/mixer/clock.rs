//! One bounded summary per input and programme minute. The state contains
//! counters only. Device labels, IDs, shared instance IDs and PCM stay local.
use orange_capture::audio::Health;
use orange_sessions::Reporter;
use serde_json::json;

#[derive(Default)]
struct Window {
    minute: u64,
    blocks: u32,
    active: u32,
    min_ms: u64,
    max_ms: u64,
    peak_ppm: u32,
    adjusted: i64,
    gaps: u64,
    dropped: u64,
    space_waits: u64,
    split_packets: u64,
    prefix_samples: u64,
    space_timeouts: u64,
    max_space_wait_us: u64,
    timeout_dropped: u64,
    recovery_dropped: u64,
    reconnects: u64,
    signal_breaks: u64,
}
pub(super) struct Log {
    reporter: Option<Reporter>,
    input: &'static str,
    current: Window,
}
impl Log {
    pub fn new(reporter: Option<Reporter>, input: &'static str) -> Self {
        Self {
            reporter,
            input,
            current: Default::default(),
        }
    }
    pub fn observe(&mut self, sample: u64, h: &Health) {
        if self.reporter.is_none() {
            return;
        }
        let minute = sample / (48000 * 60);
        if minute != self.current.minute {
            self.finish();
        }
        let w = &mut self.current;
        w.minute = minute;
        w.blocks += 1;
        if h.active {
            if w.active == 0 {
                w.min_ms = h.buffered_ms;
            }
            w.active += 1;
            w.min_ms = w.min_ms.min(h.buffered_ms);
            w.max_ms = w.max_ms.max(h.buffered_ms);
            w.peak_ppm = w.peak_ppm.max(h.correction_ppm.unsigned_abs());
        }
        w.adjusted = h.adjusted_samples;
        w.gaps = h.gaps;
        w.dropped = h.dropped;
        w.space_waits = h.space_waits;
        w.split_packets = h.split_packets;
        w.prefix_samples = h.prefix_samples;
        w.space_timeouts = h.space_timeouts;
        w.max_space_wait_us = h.max_space_wait_us;
        w.timeout_dropped = h.timeout_dropped;
        w.recovery_dropped = h.recovery_dropped;
        w.reconnects = h.reconnects;
        w.signal_breaks = h.signal_breaks;
    }
    pub fn finish(&mut self) {
        if self.current.blocks == 0 {
            return;
        }
        let w = std::mem::take(&mut self.current);
        if let Some(reporter) = &self.reporter {
            reporter.observe(&json!({"audio_clock":{
                "input":self.input,"minute":w.minute,"blocks":w.blocks,"active":w.active,
                "min_ms":w.min_ms,"max_ms":w.max_ms,"peak_ppm":w.peak_ppm,
                "adjusted":w.adjusted,"gaps":w.gaps,"dropped":w.dropped,"reconnects":w.reconnects,
                "split_packets":w.split_packets,"prefix_samples":w.prefix_samples,
                "signal_breaks":w.signal_breaks,"space_waits":w.space_waits,"space_timeouts":w.space_timeouts,
                "max_space_wait_us":w.max_space_wait_us,"timeout_dropped":w.timeout_dropped,"recovery_dropped":w.recovery_dropped
            }}));
        }
    }
}
impl Drop for Log {
    fn drop(&mut self) {
        self.finish();
    }
}

#[test]
fn minute_boundary_and_partial_tail_export_only_numeric_input_details() {
    let tmp = tempfile::tempdir().unwrap();
    let launch = orange_sessions::Launch {
        id: "57".repeat(16),
        room_id: 1,
        revision: 1,
        title: "private".into(),
        actor_key: "".into(),
    };
    let mut journal =
        orange_sessions::Journal::begin(tmp.path(), &launch, "scene", "", &[]).unwrap();
    {
        let mut mic = Log::new(Some(journal.reporter()), "microphone");
        let mut system = Log::new(Some(journal.reporter()), "system");
        let mut h = Health {
            instance: Some(876543219),
            state: "private-device",
            active: true,
            correction_ppm: -510,
            adjusted_samples: -1234,
            buffered_ms: 29,
            dropped: 12,
            space_waits: 7,
            split_packets: 2,
            prefix_samples: 5280,
            space_timeouts: 2,
            max_space_wait_us: 61_234,
            timeout_dropped: 9,
            recovery_dropped: 2,
            gaps: 1,
            reconnects: 2,
            signal_live: true,
            signal_breaks: 3,
        };
        mic.observe(0, &h);
        h.buffered_ms = 41;
        mic.observe(48000 * 60 - 1600, &h);
        h.active = false;
        system.observe(0, &h);
        system.finish();
        mic.observe(48000 * 60, &h);
    }
    journal.close("operator_stop").unwrap();
    let mut data = vec![];
    orange_sessions::export(tmp.path(), 1, &launch.id, &mut data).unwrap();
    let report = String::from_utf8(data).unwrap();
    assert_eq!(report.matches("audio_clock").count(), 3, "{report}");
    for text in [
        "麦克风",
        "系统声音",
        "29–41 ms",
        "510 ppm",
        "信号中断 3 次",
        "其中恢复时清理 2 点",
        "等待缓冲空间 7 次，超时 2 次",
        "最长等待 61.23 ms，超时丢弃 9 点",
        "分批接收 2 包，先入队 5280 点",
        "-1234",
        "第 2 分钟",
        "未收到完整音频块",
    ] {
        assert!(report.contains(text), "{report}");
    }
    assert!(!report.contains("private-device") && !report.contains("876543219"));
}

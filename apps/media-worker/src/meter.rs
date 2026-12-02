use orange_program::usage::Sample;
use std::io::Write;
use std::sync::{Mutex, OnceLock};

#[derive(Default)]
struct Meter {
    sample: Sample,
    frames: Vec<u64>,
}
static METER: OnceLock<Mutex<Meter>> = OnceLock::new();
mod gpu;

impl Meter {
    fn packet(&mut self, id: &str, bytes: usize, video_frame: Option<u32>) {
        let output = self.sample.outputs.get_mut(id).expect("configured target");
        output.bytes += bytes as i64;
        self.sample.sequence += 1;
        if let Some(timestamp) = video_frame {
            output.frames += 1;
            // Outputs may lag or reconnect independently. Count a programme frame once across all of them.
            let frame = timestamp as usize / 40;
            let word = frame / 64;
            if self.frames.len() <= word {
                self.frames.resize(word + 1, 0);
            }
            let bit = 1u64 << (frame % 64);
            if self.frames[word] & bit == 0 {
                self.frames[word] |= bit;
                self.sample.programme_frames += 1;
            }
        }
    }
}
pub fn init<'a>(ids: impl Iterator<Item = &'a str>) {
    let mut m = Meter::default();
    for id in ids {
        m.sample.outputs.insert(id.into(), Default::default());
    }
    assert!(METER.set(Mutex::new(m)).is_ok());
    std::thread::spawn(gpu::sample);
}
fn gpu_window(engine_ms: i64, window_ms: i64) {
    if let Some(m) = METER.get() {
        let mut m = m.lock().expect("usage");
        *m.sample.gpu_engine_ms.get_or_insert(0) += engine_ms;
        m.sample.gpu_sample_ms += window_ms;
        m.sample.sequence += 1;
    }
}
pub fn packet(id: &str, bytes: usize, frame: Option<u32>) {
    if let Some(m) = METER.get() {
        m.lock().expect("usage").packet(id, bytes, frame);
    }
}
pub fn retry(id: &str) {
    if let Some(m) = METER.get() {
        let mut m = m.lock().expect("usage");
        m.sample
            .outputs
            .get_mut(id)
            .expect("configured target")
            .retries += 1;
        m.sample.sequence += 1;
    }
}
pub fn model_dispatch() {
    if let Some(m) = METER.get() {
        let mut m = m.lock().expect("usage");
        m.sample.model_calls += 1;
        m.sample.sequence += 1;
    }
}
pub fn publish(sealed: bool) {
    if let Some(m) = METER.get() {
        let mut sample = m.lock().expect("usage").sample.clone();
        sample.sealed = sealed;
        let snapshot = crate::monitor::snapshot(false, None);
        let cue = &snapshot["cue"];
        let delivery:Vec<_>=snapshot["destinations"].as_array().into_iter().flatten().map(|d|serde_json::json!({
            "destination":d["destination"],"connection":d["connection"].as_i64().unwrap_or(0),"state":d["state"],
            "transport":d["transport"].as_str().unwrap_or(""),"platform":d["platform"].as_str().unwrap_or("custom"),
            "ca_sha256":d["ca_sha256"],"error_kind":d["error_kind"],
            "source_origin_ms":d["source_origin_ms"],
            "meter":d["destination"].as_str().and_then(|id|sample.outputs.get(id))})).collect();
        let status = serde_json::json!({"delivery":delivery,"generation":cue["generation"],"state":cue["state"],
            "draft":if cue["state"]=="awaiting_review"{cue["draft"].as_str()}else{None}});
        let event = serde_json::json!({"usage":sample,"operator_status":status});
        if sealed {
            let mut stdout = std::io::stdout().lock();
            let _ = writeln!(stdout, "{event}").and_then(|_| stdout.flush());
        } else {
            crate::monitor::report(event);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_unique_programme_frames_across_late_and_reconnected_outputs() {
        let mut meter = Meter::default();
        for id in ["a", "b"] {
            meter.sample.outputs.insert(id.into(), Default::default());
        }
        for (id, ts) in [("a", 0), ("a", 40), ("b", 0), ("b", 120), ("a", 120)] {
            meter.packet(id, 17, Some(ts));
        }
        meter.packet("b", 6, None);
        assert_eq!(meter.sample.programme_frames, 3);
        assert_eq!(meter.sample.outputs["b"].frames, 2);
        assert_eq!(meter.sample.outputs["b"].bytes, 40);
    }
}

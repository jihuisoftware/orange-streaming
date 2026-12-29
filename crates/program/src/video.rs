//! One frozen output profile per programme. Orientation remains per destination.
pub mod convert;
pub mod watch;
use crate::{canvas::Canvas, signal::SAMPLE_RATE};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    P540,
    #[default]
    P720,
    P1080,
}
impl Resolution {
    pub const ALL: [Self; 3] = [Self::P540, Self::P720, Self::P1080];
    pub fn short_edge(self) -> u32 {
        match self {
            Self::P540 => 540,
            Self::P720 => 720,
            Self::P1080 => 1080,
        }
    }
    pub fn size(self, canvas: Canvas) -> (u32, u32) {
        let h = self.short_edge();
        let w = h * 16 / 9;
        match canvas {
            Canvas::Landscape => (w, h),
            Canvas::Portrait => (h, w),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rate {
    #[default]
    Fps25,
    Fps30,
}
impl Rate {
    pub fn fps(self) -> u32 {
        match self {
            Self::Fps25 => 25,
            Self::Fps30 => 30,
        }
    }
    pub fn samples(self) -> usize {
        (SAMPLE_RATE / self.fps()) as usize
    }
}

/// Cumulative programme-thread work at the latest frame-rate report. Excludes
/// waiting for the next tick. Frame lateness and network delivery are separate.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameWork {
    pub frames: u64,
    pub over_budget: u64,
    pub inputs_us: u64,
    pub composition_us: u64,
    pub publish_us: u64,
    pub peak_us: u64,
}

/// The three stages of one actual frame. Never combine independently observed
/// stage maxima. Frame numbers use the same zero-based clock as the worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeakFrame {
    pub frame: u64,
    pub inputs_us: u64,
    pub composition_us: u64,
    pub publish_us: u64,
}
impl PeakFrame {
    pub fn matches(&self, work: &FrameWork) -> bool {
        let sum = self
            .inputs_us
            .checked_add(self.composition_us)
            .and_then(|v| v.checked_add(self.publish_us));
        self.frame < work.frames
            && self.inputs_us <= work.inputs_us
            && self.composition_us <= work.composition_us
            && self.publish_us <= work.publish_us
            && sum
                .and_then(|value| work.peak_us.checked_sub(value))
                .is_some_and(|rounding| rounding <= 2)
    }
}
#[derive(Default)]
pub struct Timings {
    pub work: FrameWork,
    pub peak: Option<PeakFrame>,
    longest: std::time::Duration,
}
impl Timings {
    pub fn observe(&mut self, rate: Rate, stages: [std::time::Duration; 3]) {
        let elapsed = stages.into_iter().fold(
            std::time::Duration::ZERO,
            std::time::Duration::saturating_add,
        );
        if self.peak.is_none() || elapsed > self.longest {
            self.longest = elapsed;
            let [inputs_us, composition_us, publish_us] =
                stages.map(|t| u64::try_from(t.as_micros()).unwrap_or(u64::MAX));
            self.peak = Some(PeakFrame {
                frame: self.work.frames,
                inputs_us,
                composition_us,
                publish_us,
            });
        }
        self.work.observe(rate, stages);
    }
}

#[test]
fn peak_keeps_one_actual_frame_including_sub_microsecond_ties() {
    use std::time::Duration;
    let mut timing = Timings::default();
    for ns in [
        [2_000_000, 35_000_000, 3_000_000],
        [31_000_999, 6_000_999, 3_000_999],
        [1_000_000, 1_000_000, 38_000_000],
    ] {
        timing.observe(Rate::Fps25, ns.map(Duration::from_nanos));
    }
    let peak = timing.peak.unwrap();
    assert_eq!(timing.work.peak_us, 40002);
    assert_eq!(
        peak,
        PeakFrame {
            frame: 1,
            inputs_us: 31000,
            composition_us: 6000,
            publish_us: 3000
        }
    );
    assert!(peak.matches(&timing.work));
    assert!(!PeakFrame { frame: 3, ..peak }.matches(&timing.work));
    assert!(
        !PeakFrame {
            inputs_us: u64::MAX,
            ..peak
        }
        .matches(&timing.work)
    );
    assert!(
        !PeakFrame {
            publish_us: 2999,
            ..peak
        }
        .matches(&timing.work)
    );
}

impl FrameWork {
    pub fn observe(&mut self, rate: Rate, stages: [std::time::Duration; 3]) {
        let [inputs, composition, publish] = stages;
        let us = |value: std::time::Duration| u64::try_from(value.as_micros()).unwrap_or(u64::MAX);
        let total = inputs.saturating_add(composition).saturating_add(publish);
        self.frames = self.frames.saturating_add(1);
        if total.as_nanos() * u128::from(rate.fps()) > 1_000_000_000 {
            self.over_budget = self.over_budget.saturating_add(1);
        }
        self.inputs_us = self.inputs_us.saturating_add(us(inputs));
        self.composition_us = self.composition_us.saturating_add(us(composition));
        self.publish_us = self.publish_us.saturating_add(us(publish));
        self.peak_us = self.peak_us.max(us(total));
    }
}

#[test]
fn frame_budget_counts_slow_frames_at_the_selected_rate_without_rounding() {
    use std::time::Duration;
    let mut work = FrameWork::default();
    let stages = [
        Duration::from_millis(3),
        Duration::from_millis(9),
        Duration::from_millis(28),
    ];
    work.observe(Rate::Fps25, stages);
    assert_eq!(work.over_budget, 0);
    work.observe(Rate::Fps30, stages);
    for tail in [33_333_333, 33_333_334] {
        work.observe(
            Rate::Fps30,
            [Duration::ZERO, Duration::ZERO, Duration::from_nanos(tail)],
        );
    }
    assert_eq!(
        work,
        FrameWork {
            frames: 4,
            over_budget: 2,
            inputs_us: 6000,
            composition_us: 18000,
            publish_us: 122666,
            peak_us: 40000
        }
    );
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub resolution: Resolution,
    pub rate: Rate,
    pub bitrate_kbps: u32,
    /// Opaque identifier returned by the local worker, never a library path.
    pub encoder: Option<String>,
}
/// Target for the native mono 48 kHz AAC encoder on both platforms.
pub const AAC_KBPS: u32 = 96;

impl Default for Profile {
    fn default() -> Self {
        Self {
            resolution: Resolution::default(),
            rate: Rate::default(),
            bitrate_kbps: 2500,
            encoder: None,
        }
    }
}
impl Profile {
    pub const MIN_KBPS: u32 = 500;
    pub const MAX_KBPS: u32 = 12000;
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(Self::MIN_KBPS..=Self::MAX_KBPS).contains(&self.bitrate_kbps) {
            return Err("视频目标码率应在 500–12000 kbps 之间");
        }
        if self
            .encoder
            .as_ref()
            .is_some_and(|s| s.len() != 32 || !s.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            return Err("视频编码器标识无效");
        }
        Ok(())
    }
    pub fn description(&self) -> String {
        format!(
            "{}p · {} fps · 目标 {} kbps",
            self.resolution.short_edge(),
            self.rate.fps(),
            self.bitrate_kbps
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Encoder {
    pub id: String,
    pub name: String,
}

/// Reblock each consecutive video tick's audio to the fixed monitor protocol.
/// A partial block is never padded or replayed when a subscriber connects.
pub struct MonitorClock {
    pcm: [i16; crate::monitor_feed::SAMPLES],
    used: usize,
    next: u64,
}
impl Default for MonitorClock {
    fn default() -> Self {
        Self {
            pcm: [0; crate::monitor_feed::SAMPLES],
            used: 0,
            next: 0,
        }
    }
}
impl MonitorClock {
    pub fn silence_pending(&mut self) {
        self.pcm[..self.used].fill(0);
    }
    pub fn push(
        &mut self,
        sample: u64,
        mut data: &[i16],
        mut emit: impl FnMut(u64, &[i16; crate::monitor_feed::SAMPLES]),
    ) {
        if self.next != sample {
            self.next = sample;
            self.used = 0;
        }
        while !data.is_empty() {
            let n = (self.pcm.len() - self.used).min(data.len());
            self.pcm[self.used..self.used + n].copy_from_slice(&data[..n]);
            self.used += n;
            self.next += n as u64;
            data = &data[n..];
            if self.used == self.pcm.len() {
                emit(self.next - self.used as u64, &self.pcm);
                self.used = 0;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minute_at_either_rate_keeps_monitor_clock_and_pcm_exact() {
        for rate in [Rate::Fps25, Rate::Fps30] {
            let mut clock = MonitorClock::default();
            let mut count = 0;
            for frame in 0..60 * rate.fps() as usize {
                let at = frame * rate.samples();
                let data: Vec<_> = (at..at + rate.samples()).map(|i| i as i16).collect();
                clock.push(at as u64, &data, |start, pcm| {
                    assert_eq!(start, count * 1920);
                    assert!(
                        pcm.iter()
                            .enumerate()
                            .all(|(i, &v)| v == (start as usize + i) as i16)
                    );
                    count += 1;
                });
            }
            assert_eq!(count, 1500);
            assert_eq!(clock.used, 0);
        }
    }
    #[test]
    fn old_defaults_and_validation() {
        let profile: Profile = serde_json::from_str("{}").unwrap();
        assert_eq!(profile.resolution.size(Canvas::Portrait), (720, 1280));
        assert_eq!(profile.rate.samples(), 1920);
        assert_eq!(profile.bitrate_kbps, 2500);
        for value in [0, 499, 12001, u32::MAX] {
            assert!(
                Profile {
                    bitrate_kbps: value,
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
        assert!(serde_json::from_str::<Profile>(r#"{"rate":"fps60"}"#).is_err());
    }
}

//! Session-relative attenuation for the scene media buses. Each lane is
//! independent and follows absolute programme samples, including across cuts.
use super::MediaBuses;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

/// Gain in millionths. One step per sample even on a long full-range fade.
pub const FULL: u32 = 1_000_000;
pub const MAX_MS: u16 = 10_000;
pub const LABELS: [&str; 3] = ["推流", "录像", "监听"];

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Targets {
    pub stream: Option<u8>,
    pub recording: Option<u8>,
    pub monitor: Option<u8>,
}

impl Targets {
    pub fn lanes(self) -> [Option<u8>; 3] {
        [self.stream, self.recording, self.monitor]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub revision: u64,
    pub gate: u64,
    pub fade_ms: u16,
    pub targets: Targets,
}
impl Edit {
    pub fn valid(self) -> bool {
        let values = self.targets.lanes();
        self.fade_ms <= MAX_MS
            && values.iter().any(Option::is_some)
            && values.into_iter().flatten().all(|v| v <= 100)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Applied,
    Held,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub revision: u64,
    pub sample_48k: u64,
    pub outcome: Outcome,
    pub fade_ms: u16,
    pub from: [u32; 3],
    pub to: [Option<u32>; 3],
}
impl Event {
    pub fn valid(&self) -> bool {
        self.revision > 0
            && self.fade_ms <= MAX_MS
            && self.from.iter().all(|&v| v <= FULL)
            && self.to.iter().any(Option::is_some)
            && match self.outcome {
                Outcome::Applied => self
                    .to
                    .iter()
                    .flatten()
                    .all(|&v| v <= FULL && v.is_multiple_of(FULL / 100)),
                Outcome::Held | Outcome::Cancelled => {
                    self.fade_ms == 0 && self.to == self.from.map(Some)
                }
            }
    }
    pub fn description(&self) -> String {
        let what = match self.outcome {
            Outcome::Applied => format!("{} 毫秒", self.fade_ms),
            Outcome::Held => "切入备用，保持当时比例".into(),
            Outcome::Cancelled => "备用状态变化，取消待执行设置并保持原比例".into(),
        };
        let lanes = self
            .to
            .iter()
            .enumerate()
            .filter_map(|(i, &value)| {
                value.map(|v| {
                    format!(
                        "{} {:.1}% → {:.1}%",
                        LABELS[i],
                        percent(self.from[i]),
                        percent(v)
                    )
                })
            })
            .collect::<Vec<_>>()
            .join(" · ");
        format!(
            "节目 {:.3} 秒 · 素材音量 · {what} · {lanes}",
            self.sample_48k as f64 / 48000.
        )
    }
}
pub fn percent(gain: u32) -> f32 {
    gain as f32 / (FULL / 100) as f32
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Lane {
    pub current: u32,
    pub target: u32,
    pub remaining_ms: u16,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Status {
    pub revision: u64,
    pub pending: bool,
    pub lanes: [Lane; 3],
    pub last: Option<Event>,
}
impl Status {
    pub fn valid(&self) -> bool {
        self.lanes.iter().all(|v| {
            v.current <= FULL
                && v.target <= FULL
                && v.remaining_ms <= MAX_MS
                && (v.remaining_ms > 0 || v.current == v.target)
        }) && self
            .last
            .is_none_or(|e| e.valid() && e.revision <= self.revision)
    }
}

#[derive(Clone, Copy, Debug)]
struct Ramp {
    start: u64,
    from: u32,
    to: u32,
    duration: u32,
}
impl Default for Ramp {
    fn default() -> Self {
        Self {
            start: 0,
            from: FULL,
            to: FULL,
            duration: 0,
        }
    }
}
impl Ramp {
    fn new(at: u64, from: u32, to: u32, ms: u16) -> Self {
        Self {
            start: at,
            from,
            to,
            duration: if from == to { 0 } else { u32::from(ms) * 48 },
        }
    }
    fn remaining(self, sample: u64) -> u64 {
        u64::from(self.duration).saturating_sub(sample.saturating_sub(self.start))
    }
    fn at(self, sample: u64) -> u32 {
        let left = self.remaining(sample);
        if left == 0 {
            return self.to;
        }
        let n = u64::from(self.duration);
        ((u64::from(self.from) * left + u64::from(self.to) * (n - left) + n / 2) / n) as u32
    }
    fn level(self, sample: u64) -> Lane {
        Lane {
            current: self.at(sample),
            target: self.to,
            remaining_ms: self.remaining(sample).div_ceil(48) as u16,
        }
    }
}

/// A small snapshot, copied out of the command lock before processing PCM.
#[derive(Clone, Copy)]
pub struct Block {
    sample: u64,
    lanes: [Ramp; 3],
}
impl Block {
    pub fn apply<const N: usize>(&self, buses: &mut MediaBuses<N>) {
        for (lane, bus) in self.lanes.iter().zip(buses) {
            let scale = |value: i32, gain: u32| {
                (i64::from(value) * i64::from(gain) / i64::from(FULL)) as i32
            };
            if lane.remaining(self.sample) == 0 {
                match lane.to {
                    FULL => {}
                    0 => bus.fill(0),
                    gain => bus.iter_mut().for_each(|v| *v = scale(*v, gain)),
                }
            } else {
                for (i, v) in bus.iter_mut().enumerate() {
                    *v = scale(*v, lane.at(self.sample.saturating_add(i as u64)));
                }
            }
        }
    }
}

#[derive(Default)]
pub struct Controller {
    revision: u64,
    next: u64,
    lanes: [Ramp; 3],
    pending: Option<Edit>,
    accepted: Option<Edit>,
    last: Option<Event>,
}
impl Controller {
    pub fn snapshot(&self) -> Status {
        Status {
            revision: self.revision,
            pending: self.pending.is_some(),
            lanes: self.lanes.map(|l| l.level(self.next)),
            last: self.last,
        }
    }

    pub fn request(&mut self, edit: Edit, gate: u64) -> Result<u64, &'static str> {
        const STALE: &str = "media fade changed";
        if !edit.valid() {
            return Err("invalid media fade");
        }
        if edit.gate != gate {
            return Err(STALE);
        }
        if self.accepted == Some(edit) {
            return Ok(self.revision);
        }
        if self.revision != edit.revision || self.pending.is_some() {
            return Err(STALE);
        }
        self.revision = self.revision.checked_add(1).ok_or(STALE)?;
        self.pending = Some(edit);
        self.accepted = Some(edit);
        Ok(self.revision)
    }

    /// The first covered frame holds the exact current gains. Recovery never
    /// starts an old fade or silently restores a previously reduced lane.
    pub fn advance<const N: usize>(
        &mut self,
        sample: u64,
        gate: Option<u64>,
    ) -> (Block, Option<Event>) {
        let pending = self.pending.take();
        let mut event = None;
        if let Some(edit) = pending.filter(|edit| gate == Some(edit.gate)) {
            let from = self.lanes.map(|l| l.at(sample));
            let to = edit
                .targets
                .lanes()
                .map(|v| v.map(|n| u32::from(n) * (FULL / 100)));
            for (i, target) in to.iter().enumerate() {
                if let Some(value) = *target {
                    self.lanes[i] = Ramp::new(sample, from[i], value, edit.fade_ms);
                }
            }
            event = Some(Event {
                revision: self.revision,
                sample_48k: sample,
                outcome: Outcome::Applied,
                fade_ms: edit.fade_ms,
                from,
                to,
            });
        } else if pending.is_some()
            || (gate.is_none() && self.lanes.iter().any(|l| l.remaining(sample) > 0))
        {
            let from = self.lanes.map(|l| l.at(sample));
            self.lanes = from.map(|n| Ramp::new(sample, n, n, 0));
            self.accepted = None;
            let outcome = if pending.is_some() {
                Outcome::Cancelled
            } else {
                self.revision = self.revision.saturating_add(1);
                Outcome::Held
            };
            event = Some(Event {
                revision: self.revision,
                sample_48k: sample,
                outcome,
                fade_ms: 0,
                from,
                to: from.map(Some),
            });
        }
        if let Some(e) = event {
            self.last = Some(e);
        }
        self.next = sample.saturating_add(N as u64);
        (
            Block {
                sample,
                lanes: self.lanes,
            },
            event,
        )
    }
}

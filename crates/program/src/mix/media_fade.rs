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
        Spec {
            fade_ms: self.fade_ms,
            targets: self.targets,
        }
        .valid()
    }
}

/// Portable playlist settings contain only duration and lane percentages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub fade_ms: u16,
    pub targets: Targets,
}
impl Spec {
    pub fn valid(self) -> bool {
        let values = self.targets.lanes();
        self.fade_ms <= MAX_MS
            && values.iter().any(Option::is_some)
            && values.into_iter().flatten().all(|v| v <= 100)
    }
    pub fn description(self) -> String {
        let changes = self
            .targets
            .lanes()
            .into_iter()
            .enumerate()
            .filter_map(|(i, value)| value.map(|v| format!("{} {v}%", LABELS[i])))
            .collect::<Vec<_>>()
            .join(" · ");
        format!("切入时素材淡变 · {} 毫秒 · {changes}", self.fade_ms)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub run: u64,
    pub round: u64,
    pub index: u32,
    pub scene: u32,
    pub requested: Spec,
}
impl Origin {
    fn valid(self) -> bool {
        self.run > 0
            && self.round > 0
            && (1..=crate::scene::MAX_SCENES as u32).contains(&self.index)
            && self.scene > 0
            && self.requested.valid()
    }
}

/// The revision and standby fence come from this run's launch review.
#[derive(Clone, Copy)]
pub struct Scheduled {
    pub prior: u64,
    pub gate: u64,
    pub origin: Origin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Applied,
    Held,
    Cancelled,
    Overridden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist: Option<Origin>,
    pub revision: u64,
    pub sample_48k: u64,
    pub outcome: Outcome,
    pub fade_ms: u16,
    pub from: [u32; 3],
    pub to: [Option<u32>; 3],
}
impl Event {
    pub fn valid(&self) -> bool {
        if self.revision == 0 || self.fade_ms > MAX_MS || self.from.iter().any(|&v| v > FULL) {
            return false;
        }
        if let Some(origin) = self.playlist {
            if !origin.valid() || self.fade_ms != origin.requested.fade_ms {
                return false;
            }
            let requested = origin.requested.targets.lanes();
            if self.to.iter().enumerate().any(|(i, &v)| {
                v.is_some() && v != requested[i].map(|n| u32::from(n) * (FULL / 100))
            }) {
                return false;
            }
        }
        match self.outcome {
            Outcome::Applied => {
                self.to.iter().any(Option::is_some)
                    && self
                        .to
                        .iter()
                        .flatten()
                        .all(|&v| v <= FULL && v.is_multiple_of(FULL / 100))
            }
            Outcome::Held | Outcome::Cancelled => {
                self.playlist.is_none() && self.fade_ms == 0 && self.to == self.from.map(Some)
            }
            Outcome::Overridden => self.playlist.is_some() && self.to == [None; 3],
        }
    }
    pub fn description(&self) -> String {
        let what = match self.outcome {
            Outcome::Applied => format!("{} 毫秒", self.fade_ms),
            Outcome::Held => "切入备用，保持当时比例".into(),
            Outcome::Cancelled => "备用状态变化，取消待执行设置并保持原比例".into(),
            Outcome::Overridden => "保留现场设置".into(),
        };
        let mut pieces = vec![format!(
            "节目 {:.3} 秒 · 素材音量",
            self.sample_48k as f64 / 48000.
        )];
        if let Some(p) = self.playlist {
            pieces.push(format!(
                "轮播 #{} 第 {} 轮第 {} 项 · 场景 #{}",
                p.run, p.round, p.index, p.scene
            ));
        }
        pieces.push(what);
        for (i, label) in LABELS.iter().enumerate() {
            if let Some(v) = self.to[i] {
                pieces.push(format!(
                    "{label} {:.1}% → {:.1}%",
                    percent(self.from[i]),
                    percent(v)
                ));
            } else if self
                .playlist
                .is_some_and(|p| p.requested.targets.lanes()[i].is_some())
            {
                pieces.push(format!("{label}现场优先"));
            }
        }
        pieces.join(" · ")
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
    /// Revision of the latest live operator change on each lane.
    #[serde(default)]
    pub manual: [u64; 3],
    pub revision: u64,
    pub pending: bool,
    pub lanes: [Lane; 3],
    pub last: Option<Event>,
}
impl Status {
    pub fn valid(&self) -> bool {
        self.manual.iter().all(|&r| r <= self.revision)
            && self.lanes.iter().all(|v| {
                v.current <= FULL
                    && v.target <= FULL
                    && v.remaining_ms <= MAX_MS
                    && (v.remaining_ms > 0 || v.current == v.target)
            })
            && self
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
    manual: [u64; 3],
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
            manual: self.manual,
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
            return Ok(edit.revision + 1);
        }
        if self.revision != edit.revision || self.pending.is_some() {
            return Err(STALE);
        }
        self.revision = self.revision.checked_add(1).ok_or(STALE)?;
        self.pending = Some(edit);
        self.accepted = Some(edit);
        Ok(self.revision)
    }

    /// Arm on the first primary block while the standby lock still fences
    /// other commands. The public lane starts at zero even when its held
    /// level was higher. No other bus is reset.
    pub fn return_stream(&mut self, edit: Edit, gate: u64) -> bool {
        if edit.revision != self.revision
            || !matches!(edit.targets.lanes(), [Some(_), None, None])
            || self.request(edit, gate).is_err()
        {
            return false;
        }
        self.lanes[0] = Ramp::new(self.next, 0, 0, 0);
        true
    }

    fn apply(
        &mut self,
        sample: u64,
        fade_ms: u16,
        targets: [Option<u8>; 3],
        playlist: Option<Origin>,
    ) -> Event {
        let from = self.lanes.map(|l| l.at(sample));
        let to = targets.map(|v| v.map(|n| u32::from(n) * (FULL / 100)));
        for (i, &target) in to.iter().enumerate() {
            if let Some(value) = target {
                self.lanes[i] = Ramp::new(sample, from[i], value, fade_ms);
            }
        }
        Event {
            playlist,
            revision: self.revision,
            sample_48k: sample,
            outcome: if to == [None; 3] {
                Outcome::Overridden
            } else {
                Outcome::Applied
            },
            fade_ms,
            from,
            to,
        }
    }

    /// Resolve the manual edit first. Even on this exact boundary it takes
    /// ownership of just the lanes the operator touched until the next run.
    pub fn advance_with<const N: usize>(
        &mut self,
        sample: u64,
        gate: Option<u64>,
        cue: Option<Scheduled>,
    ) -> (Block, [Option<Event>; 2]) {
        let (mut block, manual) = self.advance::<N>(sample, gate);
        let mut scheduled = None;
        if let Some(c) = cue
            && Some(c.gate) == gate
            && c.origin.valid()
            && c.prior <= self.revision
        {
            let mut targets = c.origin.requested.targets.lanes();
            for (target, revision) in targets.iter_mut().zip(self.manual) {
                if revision > c.prior {
                    *target = None;
                }
            }
            if targets != [None; 3] {
                let Some(next) = self.revision.checked_add(1) else {
                    return (block, [manual, None]);
                };
                self.revision = next;
            }
            scheduled =
                Some(self.apply(sample, c.origin.requested.fade_ms, targets, Some(c.origin)));
            self.last = scheduled;
            block.lanes = self.lanes;
        }
        (block, [manual, scheduled])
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
            let targets = edit.targets.lanes();
            for (i, lane) in targets.iter().enumerate() {
                if lane.is_some() {
                    self.manual[i] = self.revision;
                }
            }
            event = Some(self.apply(sample, edit.fade_ms, targets, None));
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
                playlist: None,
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

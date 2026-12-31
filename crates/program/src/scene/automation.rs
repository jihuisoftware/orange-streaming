//! A one-shot switch on the 48 kHz programme clock, never part of a saved
//! scene. Journal entries identify layers and scene numbers, not local inputs.
use super::transition::Transition;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Trigger {
    /// UTC instant approved at the desk. The offset is frozen only for display.
    AtTime {
        unix_seconds: u64,
        offset_minutes: i16,
    },
    SlideshowEnd {
        layer: u32,
        duration_ms: u32,
        slides_revision: u64,
    },
    After {
        seconds: u32,
    },
    Countdown {
        layer: u32,
        seconds: u32,
        #[serde(default, skip_serializing_if = "is_initial")]
        timer_revision: u64,
    },
    MediaEnd {
        layer: u32,
        media_revision: u64,
    },
}
/// The approved action associated with a specific visual source visit.
/// A pending transport edit cannot silently acquire a new link.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Link {
    #[default]
    Free,
    Automatic {
        revision: u64,
    },
    Playlist {
        run: u64,
        final_hold: bool,
    },
}

impl Link {
    pub fn free(&self) -> bool {
        *self == Self::Free
    }
    pub fn valid(self) -> bool {
        match self {
            Self::Free => true,
            Self::Automatic { revision } => revision > 0,
            Self::Playlist { run, .. } => run > 0,
        }
    }
}

fn is_initial(value: &u64) -> bool {
    *value == 0
}

pub const CLOCK_WINDOW_MS: u64 = 86_400_000;
pub const CLOCK_GRACE_MS: u64 = 2_000;
impl Trigger {
    pub fn target_ms(self) -> Option<u64> {
        if let Self::AtTime { unix_seconds, .. } = self {
            unix_seconds.checked_mul(1000)
        } else {
            None
        }
    }
    pub(crate) fn valid_fire(self, observed: u64, early: bool) -> bool {
        let Some(target) = self.target_ms() else {
            return false;
        };
        if early {
            observed <= target.saturating_add(CLOCK_GRACE_MS)
                && target.saturating_sub(observed) <= CLOCK_WINDOW_MS
        } else {
            observed
                .checked_sub(target)
                .is_some_and(|d| d <= CLOCK_GRACE_MS)
        }
    }
    pub fn upcoming(self, now_ms: u64) -> bool {
        self.valid()
            && self
                .target_ms()
                .and_then(|target| target.checked_sub(now_ms))
                .is_some_and(|delta| (1..=CLOCK_WINDOW_MS).contains(&delta))
    }
    pub fn valid(self) -> bool {
        match self {
            Self::AtTime {
                unix_seconds,
                offset_minutes,
            } => {
                (-840..=840).contains(&offset_minutes)
                    && unix_seconds > 0
                    && self.target_ms().is_some()
            }
            Self::After { seconds } => (1..=crate::end_timer::MAX_SECONDS).contains(&seconds),
            Self::SlideshowEnd {
                layer, duration_ms, ..
            } => super::slideshow::valid_end(layer, duration_ms),
            Self::MediaEnd { layer, .. } => layer > 0,
            Self::Countdown { layer, seconds, .. } => {
                layer > 0 && (1..=crate::end_timer::MAX_SECONDS).contains(&seconds)
            }
        }
    }
    pub fn label(self) -> String {
        match self {
            Self::AtTime {
                unix_seconds,
                offset_minutes,
            } => {
                let t = (i64::from(offset_minutes) * 60 + (unix_seconds % 86400) as i64)
                    .rem_euclid(86400);
                let sign = if offset_minutes < 0 { '-' } else { '+' };
                let offset = offset_minutes.unsigned_abs();
                format!(
                    "指定时刻 {:02}:{:02}:{:02} UTC{sign}{:02}:{:02}",
                    t / 3600,
                    t / 60 % 60,
                    t % 60,
                    offset / 60,
                    offset % 60
                )
            }
            Self::After { seconds } => format!("倒计时 {}", crate::end_timer::duration(seconds)),
            Self::SlideshowEnd { layer, .. } => format!("图片轮播 #{layer} 播完"),
            Self::MediaEnd { layer, .. } => format!("媒体图层 #{layer} 播完"),
            Self::Countdown { layer, seconds, .. } => {
                format!("计时器 #{layer} 归零（{seconds} 秒）")
            }
        }
    }
}

/// Edits apply only to the relative delay of an already approved take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DelayAction {
    Pause,
    Resume,
    Extend,
    Restart,
}

pub const EXTEND_SECONDS: u32 = 10;
pub const MAX_DELAY_SAMPLES: u64 = crate::end_timer::MAX_SECONDS as u64 * 48_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DelayChange {
    pub action: DelayAction,
    pub paused: bool,
    pub remaining_48k: u64,
}

impl DelayChange {
    fn valid(self, trigger: Trigger) -> bool {
        let Trigger::After { seconds } = trigger else {
            return false;
        };
        (1..=MAX_DELAY_SAMPLES).contains(&self.remaining_48k)
            && match self.action {
                DelayAction::Pause => self.paused,
                DelayAction::Resume => !self.paused,
                DelayAction::Extend => self.remaining_48k > u64::from(EXTEND_SECONDS) * 48_000,
                DelayAction::Restart => self.remaining_48k == u64::from(seconds) * 48_000,
            }
    }

    fn label(self) -> String {
        let action = match self.action {
            DelayAction::Pause => "已暂停切场倒计时".to_owned(),
            DelayAction::Resume => "已继续切场倒计时".to_owned(),
            DelayAction::Extend => format!("切场倒计时增加 {EXTEND_SECONDS} 秒"),
            DelayAction::Restart => "已重置切场倒计时".to_owned(),
        };
        let held = if self.paused && self.action != DelayAction::Pause {
            " · 仍暂停"
        } else {
            ""
        };
        format!(
            "{action} · 剩余 {:.3} 秒{held}",
            self.remaining_48k as f64 / 48_000.
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected: u64,
    pub gate: u64,
    pub prior: u64,
    pub trigger: Trigger,
    pub transition: Transition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Armed,
    Cancelled,
    Covered,
    SourceChanged,
    MixChanged,
    Missed,
    ClockChanged,
    Triggered,
    Failed,
    Applied,
    Ended,
}
impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Armed => "已安排自动切场",
            Self::Cancelled => "已取消自动切场",
            Self::Covered => "已转入备用，自动切场已取消",
            Self::SourceChanged => "原媒体循环、失效或已更换，自动切场已取消",
            Self::MixChanged => "混音或输入已变化，未执行自动切场",
            Self::Missed => "已错过指定时刻，自动切场已取消",
            Self::ClockChanged => "系统时间发生变化，自动切场已取消",
            Self::Triggered => "已触发，等待切场完成",
            Self::Failed => "目标来源未就绪，已保留原场景",
            Self::Applied => "自动切场完成",
            Self::Ended => "本场已结束，自动切场未完成",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mix_slot: Option<crate::mix::memory::Slot>,
    pub origin_version: u64,
    pub target: u32,
    pub trigger: Trigger,
    pub transition: Transition,
    pub phase: Phase,
    pub armed_48k: u64,
    pub sample_48k: u64,
    pub triggered_48k: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triggered_unix_ms: Option<u64>,
    pub early: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_change: Option<DelayChange>,
}
impl Event {
    pub fn valid(self) -> bool {
        self.revision != 0
            && self.target != 0
            && self.trigger.valid()
            && self.clock_valid()
            && self.delay_change.is_none_or(|change| {
                self.phase == Phase::Armed
                    && self.revision > 1
                    && !self.early
                    && change.valid(self.trigger)
            })
            && self.transition.validate().is_ok()
            && self.sample_48k >= self.armed_48k
            && (self.phase != Phase::MixChanged || self.mix_slot.is_some())
            && (matches!(self.phase, Phase::Ended | Phase::MixChanged)
                || self.triggered_48k.is_some()
                    == matches!(
                        self.phase,
                        Phase::Triggered | Phase::Applied | Phase::Failed
                    ))
            && self
                .triggered_48k
                .is_none_or(|t| (self.armed_48k..=self.sample_48k).contains(&t))
    }
    fn clock_valid(self) -> bool {
        let clock_only = matches!(self.phase, Phase::Missed | Phase::ClockChanged);
        if self.trigger.target_ms().is_none() {
            return !clock_only && self.triggered_unix_ms.is_none();
        }
        match (self.triggered_48k, self.triggered_unix_ms) {
            (None, None) => !self.early,
            (Some(_), Some(observed)) => {
                !clock_only && self.trigger.valid_fire(observed, self.early)
            }
            _ => false,
        }
    }
    pub fn action_label(self) -> String {
        let label = self
            .delay_change
            .map(DelayChange::label)
            .unwrap_or_else(|| self.phase.label().to_owned());
        match self.mix_slot {
            Some(slot) => format!("{label} · 联动混音 {slot:?}"),
            None => label,
        }
    }
    pub fn description(self) -> String {
        format!(
            "{} · 场景 #{} · {} · {} · 节目 {:.3} 秒{}{}",
            self.action_label(),
            self.target,
            self.trigger.label(),
            self.transition.effect.label(),
            self.sample_48k as f64 / 48000.,
            if self.early { " · 手动提前" } else { "" },
            match (self.trigger.target_ms(), self.triggered_unix_ms) {
                (Some(target), Some(observed)) if !self.early =>
                    format!(" · 触发偏差 +{} ms", observed.saturating_sub(target)),
                _ => String::new(),
            }
        )
    }
}

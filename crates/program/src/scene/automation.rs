//! A one-shot switch on the 48 kHz programme clock, never part of a saved
//! scene. Journal entries identify layers and scene numbers, not local inputs.
use super::transition::Transition;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Trigger {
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

impl Trigger {
    pub fn valid(self) -> bool {
        match self {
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
            Self::After { seconds } => format!("倒计时 {}", crate::end_timer::duration(seconds)),
            Self::SlideshowEnd { layer, .. } => format!("图片轮播 #{layer} 播完"),
            Self::MediaEnd { layer, .. } => format!("媒体图层 #{layer} 播完"),
            Self::Countdown { layer, seconds, .. } => {
                format!("计时器 #{layer} 归零（{seconds} 秒）")
            }
        }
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
    pub origin_version: u64,
    pub target: u32,
    pub trigger: Trigger,
    pub transition: Transition,
    pub phase: Phase,
    pub armed_48k: u64,
    pub sample_48k: u64,
    pub triggered_48k: Option<u64>,
    pub early: bool,
}
impl Event {
    pub fn valid(self) -> bool {
        self.revision != 0
            && self.target != 0
            && self.trigger.valid()
            && self.transition.validate().is_ok()
            && self.sample_48k >= self.armed_48k
            && (self.phase == Phase::Ended
                || self.triggered_48k.is_some()
                    == matches!(
                        self.phase,
                        Phase::Triggered | Phase::Applied | Phase::Failed
                    ))
            && self
                .triggered_48k
                .is_none_or(|t| (self.armed_48k..=self.sample_48k).contains(&t))
    }
    pub fn description(self) -> String {
        format!(
            "{} · 场景 #{} · {} · {} · 节目 {:.3} 秒{}",
            self.phase.label(),
            self.target,
            self.trigger.label(),
            self.transition.effect.label(),
            self.sample_48k as f64 / 48000.,
            if self.early { " · 手动提前" } else { "" }
        )
    }
}

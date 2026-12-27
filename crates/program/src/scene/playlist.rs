//! Runtime playlist metadata. Device bindings are transmitted separately
//! over the local control channel, never in these types or their event log.
use super::{MAX_SCENES, Scene, transition::Transition};
use serde::{Deserialize, Serialize};

pub const MAX_ROUNDS: u32 = 999;
pub const MAX_CARD_DELAY: u16 = 3600;

pub fn delay_fits(seconds: u16, hold: Hold, transition: Transition, last: bool) -> bool {
    seconds <= MAX_CARD_DELAY
        && (last
            || match hold {
                Hold::Seconds { seconds: duration } => u32::from(seconds) < duration,
                Hold::MediaEnd { .. } => true,
                Hold::SlideshowEnd { duration_ms, .. } => {
                    u64::from(seconds) * 48_000 + transition.samples() < u64::from(duration_ms) * 48
                }
                Hold::Countdown {
                    seconds: duration, ..
                } => {
                    u64::from(seconds) * 48_000 + transition.samples()
                        < u64::from(duration) * 48_000
                }
            })
}
pub const MAX_COMMAND: u64 = MAX_SCENES as u64 * 64 * 1024 + 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Hold {
    Seconds { seconds: u32 },
    MediaEnd { layer: u32 },
    SlideshowEnd { layer: u32, duration_ms: u32 },
    Countdown { layer: u32, seconds: u32 },
}
impl Hold {
    pub fn valid(self) -> bool {
        match self {
            Self::Seconds { seconds } => (1..=crate::end_timer::MAX_SECONDS).contains(&seconds),
            Self::MediaEnd { layer } => layer != 0,
            Self::SlideshowEnd { layer, duration_ms } => {
                super::slideshow::valid_end(layer, duration_ms)
            }
            Self::Countdown { layer, seconds } => {
                layer != 0 && (1..=crate::end_timer::MAX_SECONDS).contains(&seconds)
            }
        }
    }
    pub fn supports(self, scene: &Scene) -> bool {
        self.valid()
            && match self {
                Self::Seconds { .. } => true,
                Self::Countdown { layer, seconds } => {
                    scene.countdowns().any(|item| item == (layer, seconds))
                }
                Self::SlideshowEnd { layer, duration_ms } => scene
                    .finite_slideshows()
                    .any(|(id, show)| id == layer && show.duration_ms() == duration_ms),
                Self::MediaEnd { layer } => {
                    scene.clips().any(|(id, clip)| id == layer && !clip.repeat)
                }
            }
    }
    pub fn after_transition(self, transition: Transition) -> bool {
        match self {
            Self::Countdown { seconds, .. } => u64::from(seconds) * 48_000 > transition.samples(),
            Self::SlideshowEnd { duration_ms, .. } => {
                u64::from(duration_ms) * 48 > transition.samples()
            }
            _ => true,
        }
    }
    pub fn label(self) -> String {
        match self {
            Self::Seconds { seconds } => format!("停留 {}", crate::end_timer::duration(seconds)),
            Self::MediaEnd { layer } => format!("图层 #{layer} 播完"),
            Self::SlideshowEnd { layer, duration_ms } => {
                format!("图片轮播 #{layer} 播完（{} ms）", duration_ms)
            }
            Self::Countdown { layer, seconds } => format!("计时器 #{layer} 归零（{seconds} 秒）"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Pause,
    Resume,
    Next,
    KeepLive,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Loading,
    Ready,
    Paused,
    Resumed,
    Early,
    Triggered,
    Applied,
    Complete,
    FinalHold,
    KeepLive,
    Stopping,
    Cancelled,
    Covered,
    SourceChanged,
    NarrationFailed,
    Failed,
    Ended,
}
impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Loading => "正在准备",
            Self::Ready => "待切场景已就绪",
            Self::Paused => "已暂停轮播",
            Self::Resumed => "已继续轮播",
            Self::Early => "手动提前",
            Self::Triggered => "开始切换",
            Self::Applied => "切换完成",
            Self::Complete => "已切到最后一项，保留当前节目",
            Self::FinalHold => "末项播出中，结束后自动下播",
            Self::KeepLive => "已取消轮播下播，保留节目",
            Self::Stopping => "已触发轮播下播",
            Self::Cancelled => "已停止轮播",
            Self::Covered => "已进入备用，轮播停止",
            Self::SourceChanged => "原媒体循环或失效，轮播停止",
            Self::NarrationFailed => "随场朗读准备失败，请检查本机中文语音。尚未切场。",
            Self::Failed => "待切场景或来源不可用，轮播停止",
            Self::Ended => "本场结束，轮播停止",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub run: u64,
    pub revision: u64,
    pub phase: Phase,
    pub round: u64,
    /// Zero denotes continuous repeat until stopped by the operator.
    pub rounds: u32,
    pub index: u32,
    pub total: u32,
    pub target: u32,
    pub version: u64,
    pub sample_48k: u64,
    pub transition: Transition,
    /// Time on the preceding scene. None for the first entry.
    pub wait: Option<Hold>,
    /// Per-run consent bound to the exact hold of the final visit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_after: Option<Hold>,
}
impl Event {
    pub fn valid(self) -> bool {
        self.run > 0
            && self.revision >= self.run
            && self.round > 0
            && self.rounds <= MAX_ROUNDS
            && (self.rounds == 0 || self.round <= u64::from(self.rounds))
            && (1..=MAX_SCENES as u32).contains(&self.total)
            && (1..=self.total).contains(&self.index)
            && self.target > 0
            && self.transition.validate().is_ok()
            && self
                .finish_after
                .is_none_or(|hold| self.rounds > 0 && hold.valid())
            && (!matches!(self.phase, Phase::FinalHold | Phase::Stopping)
                || self.finish_after.is_some()
                    && self.round == u64::from(self.rounds)
                    && self.index == self.total)
            && self.wait.is_none_or(Hold::valid)
            && self.wait.is_none() == (self.round == 1 && self.index == 1)
    }
    pub fn description(self) -> String {
        format!(
            "{} · 第 {} 轮 · 第 {}/{} 项 · 场景 #{} · {} · 节目 {:.3} 秒{}",
            self.phase.label(),
            self.round,
            self.index,
            self.total,
            self.target,
            self.transition.effect.label(),
            self.sample_48k as f64 / 48000.,
            self.finish_after
                .filter(|_| !matches!(
                    self.phase,
                    Phase::Cancelled
                        | Phase::Covered
                        | Phase::SourceChanged
                        | Phase::Failed
                        | Phase::NarrationFailed
                        | Phase::Ended
                ))
                .map(|hold| format!(" · 末项{}后下播", hold.label()))
                .unwrap_or_default()
        )
    }
}

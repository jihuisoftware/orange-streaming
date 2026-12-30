//! Runtime playlist metadata. Device bindings are transmitted separately
//! over the local control channel, never in these types or their event log.
use super::{MAX_SCENES, Scene, automation::Trigger, transition::Transition};
use serde::{Deserialize, Serialize};

pub const MAX_ROUNDS: u32 = 999;
pub const MAX_CARD_DELAY: u16 = 3600;

pub fn delay_fits(seconds: u16, hold: Hold, transition: Transition, last: bool) -> bool {
    seconds <= MAX_CARD_DELAY
        && (last
            || match hold {
                Hold::Seconds { seconds: duration } => u32::from(seconds) < duration,
                Hold::MediaEnd { .. } | Hold::Operator {} => true,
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
    /// No deadline. Only an explicit release of this prepared visit may advance.
    Operator {},
    Seconds {
        seconds: u32,
    },
    MediaEnd {
        layer: u32,
    },
    SlideshowEnd {
        layer: u32,
        duration_ms: u32,
    },
    Countdown {
        layer: u32,
        seconds: u32,
    },
}
impl Hold {
    pub fn operator(self) -> bool {
        matches!(self, Self::Operator {})
    }
    pub fn can_finish(self) -> bool {
        !self.operator() && self.valid()
    }
    pub fn valid(self) -> bool {
        match self {
            Self::Operator {} => true,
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
                Self::Seconds { .. } | Self::Operator {} => true,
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
            Self::Operator {} => "等待手动切场".into(),
            Self::Seconds { seconds } => format!("停留 {}", crate::end_timer::duration(seconds)),
            Self::MediaEnd { layer } => format!("图层 #{layer} 播完"),
            Self::SlideshowEnd { layer, duration_ms } => {
                format!("图片轮播 #{layer} 播完（{} ms）", duration_ms)
            }
            Self::Countdown { layer, seconds } => format!("计时器 #{layer} 归零（{seconds} 秒）"),
        }
    }
}

/// An editable interval before the next prepared visit. This is local
/// session state. It is never written into the source playlist.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldWindow {
    pub planned_seconds: u32,
    pub current_seconds: u32,
    pub minimum_seconds: u32,
    pub remaining_48k: u64,
}

impl HoldWindow {
    /// Edits change total hold time, preserving elapsed programme samples
    /// exactly, including a partial second at the time of a pause.
    pub fn remaining_after(self, seconds: u32) -> Option<u64> {
        let valid = |s| (self.minimum_seconds..=crate::end_timer::MAX_SECONDS).contains(&s);
        if self.minimum_seconds == 0
            || !valid(self.planned_seconds)
            || !valid(self.current_seconds)
            || !valid(seconds)
            || seconds == self.current_seconds
            || self.remaining_48k == 0
        {
            return None;
        }
        let elapsed = (u64::from(self.current_seconds) * 48_000).checked_sub(self.remaining_48k)?;
        (u64::from(seconds) * 48_000)
            .checked_sub(elapsed)
            .filter(|&left| left > 0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Pause,
    Resume,
    Retime { seconds: u32 },
    Next,
    Release,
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
    Retimed,
    Early,
    Released,
    Triggered,
    Applied,
    Complete,
    FinalHold,
    KeepLive,
    Stopping,
    Cancelled,
    Covered,
    SourceChanged,
    Missed,
    ClockChanged,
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
            Self::Retimed => "已调整本次停留",
            Self::Early => "手动提前",
            Self::Released => "已确认手动切场",
            Self::Triggered => "开始切换",
            Self::Applied => "切换完成",
            Self::Complete => "已切到最后一项，保留当前节目",
            Self::FinalHold => "末项播出中，结束后自动下播",
            Self::KeepLive => "已取消轮播下播，保留节目",
            Self::Stopping => "已触发轮播下播",
            Self::Cancelled => "已停止轮播",
            Self::Covered => "已进入备用，轮播停止",
            Self::Missed => "已错过首项时刻，轮播已取消",
            Self::ClockChanged => "系统时间发生变化，定时轮播已取消",
            Self::SourceChanged => "原媒体循环或失效，轮播停止",
            Self::NarrationFailed => "随场朗读准备失败，请检查本机中文语音。尚未切场。",
            Self::Failed => "待切场景或来源不可用，轮播停止",
            Self::Ended => "本场结束，轮播停止",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    pub at: Trigger,
    pub fired_unix_ms: Option<u64>,
    pub early: bool,
}
impl Start {
    fn valid(self, phase: Phase) -> bool {
        if !self.at.valid() || self.at.target_ms().is_none() {
            return false;
        }
        if let Some(actual) = self.fired_unix_ms {
            !matches!(
                phase,
                Phase::Loading | Phase::Ready | Phase::Early | Phase::Missed | Phase::ClockChanged
            ) && self.at.valid_fire(actual, self.early)
        } else {
            !self.early
                && !matches!(
                    phase,
                    Phase::Triggered
                        | Phase::Applied
                        | Phase::FinalHold
                        | Phase::Stopping
                        | Phase::Complete
                        | Phase::Paused
                        | Phase::Resumed
                )
        }
    }
    pub fn description(self) -> String {
        let at = self.at.label();
        match (self.at.target_ms(), self.fired_unix_ms) {
            (_, Some(_)) if self.early => format!("{at} · 手动提前"),
            (Some(target), Some(fired)) => {
                format!("{at} · 触发偏差 +{} ms", fired.saturating_sub(target))
            }
            _ => at,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    /// Session-only receipt for the first visit. Never stored in a preset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Start>,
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
    /// An edit receipt. Only the current visit uses the revised wait.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retimed_from: Option<u32>,
    /// A release is still needed. The historical wait alone is ambiguous
    /// once the final visit has switched to its own shutdown deadline.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub awaiting_operator: bool,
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
                .is_none_or(|hold| self.rounds > 0 && hold.can_finish())
            && (!self.awaiting_operator
                || self.wait.is_some_and(Hold::operator)
                    && matches!(
                        self.phase,
                        Phase::Loading
                            | Phase::Ready
                            | Phase::Paused
                            | Phase::Resumed
                            | Phase::KeepLive
                    ))
            && match (self.phase, self.retimed_from, self.wait) {
                (Phase::Retimed, Some(old), Some(Hold::Seconds { seconds })) => {
                    old != seconds && (Hold::Seconds { seconds: old }).valid()
                }
                (Phase::Retimed, _, _) | (_, Some(_), _) => false,
                _ => true,
            }
            && (self.phase != Phase::Released || self.wait.is_some_and(Hold::operator))
            && (self.phase != Phase::Early || !self.wait.is_some_and(Hold::operator))
            && (!matches!(self.phase, Phase::FinalHold | Phase::Stopping)
                || self.finish_after.is_some()
                    && self.round == u64::from(self.rounds)
                    && self.index == self.total)
            && self.start.map_or(
                !matches!(self.phase, Phase::Missed | Phase::ClockChanged),
                |s| self.wait.is_none() && s.valid(self.phase),
            )
            && self.wait.is_none_or(Hold::valid)
            && self.wait.is_none() == (self.round == 1 && self.index == 1)
    }
    pub fn timing_label(self) -> String {
        match (self.retimed_from, self.wait) {
            (Some(old), Some(Hold::Seconds { seconds })) => {
                format!(" · 当前停留 {old} → {seconds} 秒")
            }
            _ => String::new(),
        }
    }
    pub fn description(self) -> String {
        format!(
            "{}{} · 第 {} 轮 · 第 {}/{} 项 · 场景 #{} · {} · 节目 {:.3} 秒{}{}{}",
            self.phase.label(),
            self.timing_label(),
            self.round,
            self.index,
            self.total,
            self.target,
            self.transition.effect.label(),
            self.sample_48k as f64 / 48000.,
            if self.awaiting_operator {
                " · 等待手动切场"
            } else {
                ""
            },
            self.start
                .map(|s| format!(" · {}", s.description()))
                .unwrap_or_default(),
            self.finish_after
                .filter(|_| !matches!(
                    self.phase,
                    Phase::Cancelled
                        | Phase::Missed
                        | Phase::ClockChanged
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

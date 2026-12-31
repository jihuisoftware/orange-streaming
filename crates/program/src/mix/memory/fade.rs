//! Interpolate fader gain on the programme clock. Only the new audio
//! follows the ramp. A disabled send, mute or zero level closes immediately.
use super::super::{Channels, Levels};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub struct Fade {
    pub from: Levels,
    pub duration_ms: u16,
    pub elapsed_48k: u64,
}

#[derive(Clone, Copy)]
pub(in crate::mix) struct Ramp {
    from: [i64; 4],
    duration: i64,
    elapsed: i64,
}

impl Fade {
    pub(in crate::mix) fn ramp(self, channels: Channels) -> Option<Ramp> {
        let duration = u64::from(self.duration_ms) * 48;
        if self.elapsed_48k >= duration {
            return None;
        }
        let old = channels.apply(self.from);
        let from = if old.mute_all {
            [0; 4]
        } else {
            [old.programme, old.presenter, old.microphone, old.system].map(|f| i64::from(f.gain()))
        };
        Some(Ramp {
            from,
            duration: duration as i64,
            elapsed: self.elapsed_48k as i64,
        })
    }
}

impl Ramp {
    // Apply the gain to the wide signal before rounding. Even i32::MIN,
    // 150% and the longest u16 duration fit in i64.
    #[inline]
    pub(in crate::mix) fn scale(self, i: usize, source: usize, value: i64, target: i64) -> i64 {
        let t = self.elapsed + i as i64;
        if target == 0 || t >= self.duration || self.from[source] == target {
            return value * target;
        }
        let gain = self.from[source] * (self.duration - t) + target * t;
        value * gain / self.duration
    }
}

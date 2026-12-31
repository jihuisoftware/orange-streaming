//! Numeric-only reports from the isolated, synthetic microphone check.
//! A worker and desk must agree on the two rates and every release condition.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[default]
    Opening,
    Ready,
    Priming,
    Voiced,
    Stalled,
    Resumed,
    Protected,
    Rejected,
    Rearmed,
    Returned,
    Released,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub fps: u32,
    pub stage: Stage,
    pub cut_48k: u64,
    pub new_breaks: u64,
    pub dropped: u64,
    pub recovery_dropped: u64,
    pub same_connection: bool,
    pub relocked: bool,
    pub stale_rejected: bool,
    pub confirmed_again: bool,
    pub voice_returned: bool,
    pub background_peaks: [i16; 3],
    pub protected_blocks: u8,
    /// The first resumed read and its eight successors, in programme order.
    #[serde(default)]
    pub breaks_at_block: [u64; 9],
    /// Wall time between successive read starts. Zero means unobserved.
    #[serde(default)]
    pub protected_gaps_us: [u64; 8],
    pub buffered_ms: u64,
    pub gaps: u64,
    pub reconnects: u64,
    pub space_waits: u64,
    pub space_timeouts: u64,
    pub max_late_us: u64,
    pub max_delivery_gap_us: u64,
}

impl Check {
    pub fn passed(&self, fps: u32) -> bool {
        let block = match fps {
            25 => 1920,
            30 => 1600,
            _ => return false,
        };
        let reserve = match (cfg!(target_os = "macos"), fps) {
            (true, 25) => 2880,
            (true, _) => 3840,
            _ => 1920,
        };
        self.fps == fps
            && self.stage == Stage::Released
            && self.cut_48k != 0
            && self.cut_48k.is_multiple_of(block)
            && self.new_breaks == 1
            && self.same_connection
            && self.reconnects == 0
            && self.relocked
            && self.stale_rejected
            && self.confirmed_again
            && self.voice_returned
            && self.background_peaks == [125; 3]
            && self.protected_blocks == 9
            && self.breaks_at_block == [1; 9]
            && self.protected_gaps_us.iter().all(|&us| us > 0)
            && self.buffered_ms <= 160
            && self.gaps == 0
            && self.space_timeouts <= self.space_waits
            && self.max_delivery_gap_us > 0
            && self.recovery_dropped == 7680 - block - reserve
            && self.dropped > self.recovery_dropped
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub version: String,
    pub os: String,
    pub arch: String,
    pub checks: [Check; 2],
}
impl Report {
    pub fn compatible(&self) -> bool {
        self.version == env!("CARGO_PKG_VERSION")
            && self.os == std::env::consts::OS
            && self.arch == std::env::consts::ARCH
            && self.checks[0].fps == 25
            && self.checks[1].fps == 30
    }
    pub fn passed(&self) -> bool {
        self.compatible() && self.checks[0].passed(25) && self.checks[1].passed(30)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn valid() -> Check {
        Check {
            fps: 25,
            stage: Stage::Released,
            cut_48k: 19200,
            new_breaks: 1,
            dropped: 5760,
            recovery_dropped: if cfg!(target_os = "macos") {
                2880
            } else {
                3840
            },
            same_connection: true,
            relocked: true,
            stale_rejected: true,
            confirmed_again: true,
            voice_returned: true,
            background_peaks: [125; 3],
            protected_blocks: 9,
            breaks_at_block: [1; 9],
            protected_gaps_us: [40_000; 8],
            buffered_ms: 40,
            gaps: 0,
            reconnects: 0,
            space_waits: 1,
            space_timeouts: 1,
            max_late_us: 2500,
            max_delivery_gap_us: 64200,
        }
    }
    #[test]
    fn no_partial_or_noisy_result_passes() {
        assert!(valid().passed(25));
        assert!(!valid().passed(30));
        for invalid in [
            Check {
                stage: Stage::Returned,
                ..valid()
            },
            Check {
                cut_48k: 1,
                ..valid()
            },
            Check {
                breaks_at_block: [1, 1, 1, 1, 2, 2, 2, 2, 2],
                ..valid()
            },
            Check {
                protected_gaps_us: [0; 8],
                ..valid()
            },
            Check {
                new_breaks: 2,
                ..valid()
            },
            Check {
                recovery_dropped: 0,
                ..valid()
            },
            Check {
                dropped: 1,
                ..valid()
            },
            Check {
                same_connection: false,
                ..valid()
            },
            Check {
                relocked: false,
                ..valid()
            },
            Check {
                stale_rejected: false,
                ..valid()
            },
            Check {
                confirmed_again: false,
                ..valid()
            },
            Check {
                voice_returned: false,
                ..valid()
            },
            Check {
                background_peaks: [125, 126, 125],
                ..valid()
            },
            Check {
                protected_blocks: 8,
                ..valid()
            },
            Check {
                buffered_ms: 161,
                ..valid()
            },
            Check { gaps: 1, ..valid() },
            Check {
                space_timeouts: 2,
                ..valid()
            },
            Check {
                max_delivery_gap_us: 0,
                ..valid()
            },
            Check {
                reconnects: 1,
                ..valid()
            },
        ] {
            assert!(!invalid.passed(25));
        }
    }
}

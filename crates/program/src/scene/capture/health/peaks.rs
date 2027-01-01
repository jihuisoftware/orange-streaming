use super::{Event, Reading};
use serde::{Deserialize, Serialize};

/// Observed programme positions. Durations are measured separately by
/// the monotonic capture clock and cannot reconstruct these positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub start_48k: u64,
    pub end_48k: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Peaks {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss: Option<Span>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub black: Option<Span>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unchanged: Option<Span>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interval {
    Loss,
    Black,
    Unchanged,
}
impl Interval {
    pub const ALL: [Self; 3] = [Self::Loss, Self::Black, Self::Unchanged];

    pub fn label(self) -> &'static str {
        match self {
            Self::Loss => "中断",
            Self::Black => "近黑",
            Self::Unchanged => "取样未变",
        }
    }

    pub fn duration_ms(self, r: &Reading) -> u64 {
        match self {
            Self::Loss => r.longest_loss_ms,
            Self::Black => r.content.map_or(0, |c| c.longest_black_ms),
            Self::Unchanged => r.content.map_or(0, |c| c.longest_unchanged_ms),
        }
    }

    pub fn span(self, event: &Event) -> Option<Span> {
        let peaks = event.peaks?;
        match self {
            Self::Loss => peaks.loss,
            Self::Black => peaks.black,
            Self::Unchanged => peaks.unchanged,
        }
    }
}

impl Event {
    pub fn valid_timing(&self) -> bool {
        if self.start_48k > self.sample_48k {
            return false;
        }
        // Old journals have durations only. Never guess their positions.
        if self.peaks.is_none() {
            return true;
        }
        Interval::ALL.into_iter().all(|kind| {
            let duration = kind.duration_ms(&self.reading);
            match kind.span(self) {
                Some(span) => {
                    duration > 0
                        && duration <= self.reading.elapsed_ms
                        && self.start_48k <= span.start_48k
                        && span.start_48k <= span.end_48k
                        && span.end_48k <= self.sample_48k
                }
                None => duration == 0,
            }
        })
    }
}

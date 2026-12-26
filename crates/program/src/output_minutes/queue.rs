//! Compare only consecutive, fully observed minutes of the same lane.
//! A rise is an observation, not proof that a queue is growing unboundedly.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Rise {
    pub generation: u64,
    pub destination: u64,
    pub first_minute: u64,
    pub last_minute: u64,
    pub initial_mean: f64,
    pub final_mean: f64,
}
impl Rise {
    pub fn increases(self) -> u64 {
        self.last_minute.saturating_sub(self.first_minute)
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Tracker {
    current: [Option<Rise>; 16],
    pub best: Option<Rise>,
}
impl Tracker {
    pub fn record(&mut self, generation: u64, slot: usize, minute: u64, mean: Option<f64>) {
        let Some(state) = self.current.get_mut(slot) else {
            return;
        };
        let Some(mean) = mean else {
            *state = None;
            return;
        };
        let next = match *state {
            Some(prev)
                if prev.generation == generation
                    && prev.last_minute.checked_add(1) == Some(minute)
                    && mean > prev.final_mean =>
            {
                Rise {
                    last_minute: minute,
                    final_mean: mean,
                    ..prev
                }
            }
            _ => Rise {
                generation,
                destination: slot as u64 + 1,
                first_minute: minute,
                last_minute: minute,
                initial_mean: mean,
                final_mean: mean,
            },
        };
        *state = Some(next);
        if next.increases() > 0
            && self.best.is_none_or(|r| {
                next.increases() > r.increases()
                    || (next.increases() == r.increases()
                        && next.final_mean - next.initial_mean > r.final_mean - r.initial_mean)
            })
        {
            self.best = Some(next);
        }
    }
}

#[test]
fn cannot_bridge_missing_or_flat_minutes_targets_or_attempts() {
    let mut t = Tracker::default();
    t.record(1, 0, 0, Some(1.));
    t.record(1, 1, 1, Some(2.));
    t.record(1, 0, 2, Some(3.));
    t.record(1, 0, 3, None);
    t.record(1, 0, 4, Some(4.));
    t.record(2, 0, 5, Some(5.));
    t.record(2, 0, 6, Some(5.));
    assert_eq!(t.best, None);
    t.record(2, 0, 7, Some(6.));
    t.record(2, 0, 8, Some(6.125));
    let best = t.best.unwrap();
    assert_eq!(
        (
            best.generation,
            best.destination,
            best.first_minute,
            best.last_minute
        ),
        (2, 1, 6, 8)
    );
    assert_eq!(best.increases(), 2);
    t.record(2, 0, 9, Some(0.));
    t.record(2, 0, 10, Some(20.));
    assert_eq!(t.best, Some(best));
}

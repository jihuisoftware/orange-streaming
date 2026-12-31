//! Renderer-independent controls timed in audio samples since the start of a session.
pub mod backup_voice;
pub mod calibration;
pub mod canvas;
pub mod captions;
pub mod end_timer;
pub mod gesture;
pub mod local_media;
pub mod materials;
pub mod mix;
pub mod monitor_feed;
pub mod output;
pub mod output_minutes;
pub mod preflight;
pub mod presenter;
pub mod recording;
pub mod resources;
pub mod room_monitor;
pub mod rundown;
pub mod scene;
pub mod signal;
pub mod standby;
pub mod team;
pub mod usage;
pub mod video;
pub mod viewing;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Control {
    Start,
    Mouth { openness: u8 },
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub sample: u64,
    pub turn: u64,
    pub control: Control,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replay {
    pub version: u32,
    pub sample_rate: u32,
    pub duration_samples: u64,
    pub events: Vec<Event>,
}

#[derive(Debug)]
pub struct InvalidReplay(&'static str);

impl fmt::Display for InvalidReplay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for InvalidReplay {}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Performance {
    active: Option<u64>,
    newest: Option<u64>,
    mouth: u8,
}

impl Performance {
    pub fn apply(&mut self, event: &Event) {
        match event.control {
            Control::Start if self.newest.is_none_or(|turn| event.turn > turn) => {
                self.newest = Some(event.turn);
                self.active = Some(event.turn);
                self.mouth = 0;
            }
            Control::Mouth { openness } if self.active == Some(event.turn) => {
                self.mouth = openness;
            }
            Control::Cancel if self.active == Some(event.turn) => {
                self.active = None;
                self.mouth = 0;
            }
            _ => {}
        }
    }

    pub fn active_turn(&self) -> Option<u64> {
        self.active
    }

    /// Mouth opening in percent of the asset's configured motion range.
    pub fn openness(&self) -> u8 {
        self.mouth
    }
}

impl Replay {
    pub fn validate(&self) -> Result<(), InvalidReplay> {
        if self.version != 1 {
            return Err(InvalidReplay("unsupported replay version"));
        }
        if self.sample_rate == 0 || self.duration_samples == 0 {
            return Err(InvalidReplay("empty audio clock"));
        }
        let mut previous = 0;
        for event in &self.events {
            if event.sample < previous || event.sample >= self.duration_samples {
                return Err(InvalidReplay("event outside the ordered sample timeline"));
            }
            if matches!(event.control, Control::Mouth { openness } if openness > 100) {
                return Err(InvalidReplay("mouth openness must be in 0..=100"));
            }
            previous = event.sample;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_rejects_out_of_order_and_past_end_events() {
        let event = |sample| Event {
            sample,
            turn: 1,
            control: Control::Start,
        };
        let mut replay = Replay {
            version: 1,
            sample_rate: 48_000,
            duration_samples: 100,
            events: vec![event(5), event(4)],
        };
        assert!(replay.validate().is_err());
        replay.events = vec![event(100)];
        assert!(replay.validate().is_err());
        replay.events = vec![event(99)];
        assert!(replay.validate().is_ok());
    }

    #[test]
    fn old_turn_cannot_reopen_mouth_or_cancel_replacement() {
        let mut pose = Performance::default();
        let mut apply = |turn, control| {
            pose.apply(&Event {
                sample: 0,
                turn,
                control,
            })
        };
        apply(1, Control::Start);
        apply(1, Control::Mouth { openness: 80 });
        apply(1, Control::Cancel);
        apply(1, Control::Start);
        apply(1, Control::Mouth { openness: 90 });
        assert_eq!(pose.active_turn(), None);
        assert_eq!(pose.openness(), 0);
        for (turn, control) in [
            (2, Control::Start),
            (2, Control::Mouth { openness: 50 }),
            (1, Control::Cancel),
        ] {
            pose.apply(&Event {
                sample: 1,
                turn,
                control,
            });
        }
        assert_eq!(pose.active_turn(), Some(2));
        assert_eq!(pose.openness(), 50);
    }
}

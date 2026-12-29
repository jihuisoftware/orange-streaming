//! Inspect the final pre-encode pixels on the programme clock. Keep a single
//! small comparison grid per enabled output, independent of desk polling.
use super::Variant;
use crate::{config::Config, monitor};
use orange_program::{
    canvas::Canvas,
    monitor_feed::Tap,
    video::watch::{Edit, Event, Kind, Lane, Mode, Output, Phase, Status, WINDOWS},
};
use std::sync::Mutex;

#[cfg(test)]
mod tests;

struct Picture<'a> {
    pixels: &'a [u8],
    size: (u32, u32),
    epoch: Tap,
}

struct Track {
    lane: Lane,
    previous: Vec<[u8; 3]>,
    epoch: Option<Tap>,
    since: u64,
}
impl Track {
    fn new(output: Output) -> Self {
        Self {
            lane: Lane {
                output,
                mode: Mode::Off,
                seconds: 5,
                phase: Phase::Off,
                black: false,
                elapsed_ms: 0,
                incidents: 0,
            },
            previous: Vec::new(),
            epoch: None,
            since: 0,
        }
    }
    fn reset(&mut self, phase: Phase) {
        self.lane.phase = phase;
        self.lane.elapsed_ms = 0;
        self.lane.black = false;
        self.epoch = None;
        self.previous.clear();
    }
    fn pending(&self) -> bool {
        matches!(self.lane.phase, Phase::Alert | Phase::Acknowledged)
    }
    fn event(&self, kind: Kind, at: u64) -> Event {
        Event {
            kind,
            at_48k: at,
            since_48k: self.since,
            output: self.lane.output,
            black: self.lane.black,
            seconds: self.lane.seconds,
            incident: self.lane.incidents,
        }
    }
    fn suspend(&mut self, phase: Phase, at: u64) -> Option<Event> {
        let event = self.pending().then(|| self.event(Kind::Interrupted, at));
        self.reset(phase);
        event
    }
    // Never copy a full frame. Use the same spatial positions at all three
    // resolutions. The alpha byte is not part of the video signal.
    fn compare(&mut self, frame: Picture<'_>) -> (bool, bool) {
        let (w, h) = (frame.size.0 as usize, frame.size.1 as usize);
        let (cols, rows) = if w > h { (48, 27) } else { (27, 48) };
        let mut same = !self.previous.is_empty();
        self.previous.resize(cols * rows, [0; 3]);
        let mut black = true;
        for y in 0..rows {
            let start = (2 * y + 1) * h / (2 * rows) * w;
            for x in 0..cols {
                let offset = 4 * (start + (2 * x + 1) * w / (2 * cols));
                let rgb = [
                    frame.pixels[offset],
                    frame.pixels[offset + 1],
                    frame.pixels[offset + 2],
                ];
                let cell = &mut self.previous[y * cols + x];
                black &= rgb.iter().all(|&v| v <= 12);
                same &= *cell == rgb;
                *cell = rgb;
            }
        }
        (black, same)
    }
    fn inspect(&mut self, start: u64, end: u64, frame: Picture<'_>) -> Option<Event> {
        let interrupted = if self.epoch != Some(frame.epoch) {
            let event = self.suspend(Phase::Inactive, start);
            self.epoch = Some(frame.epoch);
            event
        } else {
            None
        };
        let (black, same) = self.compare(frame);
        // Consecutive near-black frames count even with small level changes.
        // A change from a static slide to black must start a fresh incident.
        let continuing = self.lane.elapsed_ms > 0 && self.lane.black == black && (black || same);
        if !continuing {
            let event = self.pending().then(|| self.event(Kind::Recovered, start));
            self.since = start;
            self.lane.black = black;
            self.lane.phase = Phase::Clear;
            self.lane.elapsed_ms = 0;
            if !black && self.lane.mode == Mode::Black {
                return event.or(interrupted);
            }
            self.lane.elapsed_ms = (end - start) / 48;
            return event.or(interrupted);
        }
        self.lane.elapsed_ms = (end - self.since) / 48;
        if !self.pending() {
            self.lane.phase = Phase::Watching;
            let at = self.since + u64::from(self.lane.seconds) * 48000;
            if end >= at {
                self.lane.phase = Phase::Alert;
                self.lane.incidents += 1;
                return Some(self.event(Kind::Opened, at));
            }
        }
        None
    }
}

#[derive(Default)]
struct State {
    lanes: Vec<Track>,
    revision: u64,
    through: u64,
}
impl State {
    fn edit(&mut self, edit: Edit) -> Result<(u64, Option<Event>), &'static str> {
        let (expected, output) = match edit {
            Edit::Set {
                expected, output, ..
            }
            | Edit::Acknowledge {
                expected, output, ..
            } => (expected, output),
        };
        if self.revision != expected {
            return Err("picture watch changed");
        }
        let track = self
            .lanes
            .iter_mut()
            .find(|t| t.lane.output == output)
            .ok_or("picture watch unavailable")?;
        let event = match edit {
            Edit::Set { mode, seconds, .. } => {
                if !WINDOWS.contains(&seconds)
                    || (track.lane.mode == mode && track.lane.seconds == seconds)
                {
                    return Err("invalid picture watch");
                }
                let event = track
                    .pending()
                    .then(|| track.event(Kind::Reset, self.through));
                track.reset(if mode == Mode::Off {
                    Phase::Off
                } else {
                    Phase::Inactive
                });
                track.lane.mode = mode;
                track.lane.seconds = seconds;
                event
            }
            Edit::Acknowledge { incident, .. } => {
                if track.lane.phase != Phase::Alert || track.lane.incidents != incident {
                    return Err("picture watch changed");
                }
                track.lane.phase = Phase::Acknowledged;
                Some(track.event(Kind::Acknowledged, self.through))
            }
        };
        self.revision += 1;
        Ok((self.revision, event))
    }
}

#[derive(Default)]
pub(crate) struct Watch {
    state: Mutex<State>,
    history: Option<orange_sessions::Reporter>,
}
impl Watch {
    pub(crate) fn new(config: &Config, history: Option<orange_sessions::Reporter>) -> Self {
        let mut state = State::default();
        for canvas in [Canvas::Landscape, Canvas::Portrait] {
            if config
                .destinations
                .iter()
                .any(|d| d.canvas.unwrap_or_default() == canvas)
            {
                state.lanes.push(Track::new(Output::stream(canvas)));
            }
        }
        state.lanes.push(Track::new(Output::Recording));
        Self {
            state: Mutex::new(state),
            history,
        }
    }
    fn log(&self, event: Option<Event>) {
        if let (Some(log), Some(event)) = (&self.history, event) {
            log.observe(&serde_json::json!({"picture_event":event}));
        }
    }
    pub(crate) fn edit(&self, edit: Edit) -> Result<u64, &'static str> {
        let mut state = self.state.lock().unwrap();
        let (revision, event) = state.edit(edit)?;
        self.log(event);
        Ok(revision)
    }
    pub(crate) fn snapshot(&self) -> Status {
        let state = self.state.lock().unwrap();
        Status {
            revision: state.revision,
            lanes: state.lanes.iter().map(|t| t.lane).collect(),
        }
    }
    pub(super) fn observe(&self, config: &Config, variants: &[Variant], sample: u64) {
        let mut state = self.state.lock().unwrap();
        let end = sample + config.video.rate.samples() as u64;
        let previous = state.through;
        state.through = end;
        for track in &mut state.lanes {
            let target = track.lane.output;
            if track.lane.mode == Mode::Off {
                continue;
            }
            if previous != sample {
                self.log(track.suspend(Phase::Inactive, previous));
            }
            let frame = variants.iter().filter(|v| !v.failed).find_map(|v| {
                let size = config.video.resolution.size(v.canvas);
                if target == Output::Recording {
                    let epoch = v.file_tap?;
                    let pixels = v
                        .private
                        .as_ref()
                        .map_or(v.rgba.as_slice(), |p| p.pixels.as_slice());
                    Some(Picture {
                        pixels,
                        size,
                        epoch,
                    })
                } else if target == Output::stream(v.canvas)
                    && monitor::sending_canvas(&config.destinations, v.canvas)
                {
                    Some(Picture {
                        pixels: &v.rgba,
                        size,
                        epoch: Tap::Stream,
                    })
                } else {
                    None
                }
            });
            let event = if variants.iter().any(|v| v.covered) {
                track.suspend(Phase::Covered, sample)
            } else if let Some(frame) = frame {
                track.inspect(sample, end, frame)
            } else {
                track.suspend(Phase::Inactive, sample)
            };
            self.log(event);
        }
    }
}

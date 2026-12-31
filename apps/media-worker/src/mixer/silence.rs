//! Measure the final post-fader samples once per programme block, independently
//! of the number of canvases, destinations, status polls and attached desks.
use super::{Mixer, Outputs, Sources, json};
use orange_program::mix::silence::{
    Bus, Edit, Event, Kind, Lane, MAX_QUIET_PEAK, Phase, RECOVERY_SAMPLES, Status, WINDOWS,
};

#[derive(Default)]
struct Track {
    lane: Lane,
    scope: Option<(u64, u64)>,
    since: Option<u64>,
    recovery: u64,
}

impl Track {
    fn pending(&self) -> bool {
        matches!(self.lane.phase, Phase::Alert | Phase::Acknowledged)
    }
    fn event(&self, bus: Bus, kind: Kind, end: u64) -> Option<Event> {
        self.pending().then(|| Event {
            bus,
            kind,
            seconds: self.lane.seconds,
            incident: self.lane.incidents,
            since_48k: self.since.expect("alert start"),
            at_48k: end,
        })
    }
    fn reset(&mut self, phase: Phase) {
        self.since = None;
        self.recovery = 0;
        self.lane.phase = phase;
        self.lane.elapsed_ms = 0;
    }

    fn observe(
        &mut self,
        bus: Bus,
        block: Block,
        scope: Option<(u64, u64)>,
        peak: u16,
    ) -> Option<Event> {
        if self.lane.seconds == 0 {
            return None;
        }
        let mut event = None;
        if block.muted || scope.is_none() || scope != self.scope || block.previous != block.start {
            event = self.event(bus, Kind::Interrupted, block.previous);
            self.reset(if scope.is_some() && block.muted {
                Phase::Muted
            } else {
                Phase::Inactive
            });
            self.scope = scope;
            if block.muted || scope.is_none() {
                return event;
            }
        }
        if peak <= MAX_QUIET_PEAK {
            self.recovery = 0;
            let since = *self.since.get_or_insert(block.start);
            if !self.pending() {
                self.lane.phase = Phase::Quiet;
                let alarm = since.saturating_add(u64::from(self.lane.seconds) * 48000);
                if block.end >= alarm {
                    self.lane.phase = Phase::Alert;
                    self.lane.incidents = self.lane.incidents.saturating_add(1);
                    event = self.event(bus, Kind::Opened, alarm);
                }
            }
        } else if self.pending() {
            // A click is not a recovery. Require 200 ms of successive blocks
            // over the floor before rearming the next incident.
            self.recovery = self.recovery.saturating_add(block.end - block.start);
            if self.recovery >= RECOVERY_SAMPLES {
                event = self.event(bus, Kind::Recovered, block.end);
                self.reset(Phase::Audible);
            }
        } else {
            self.reset(Phase::Audible);
        }
        self.lane.elapsed_ms = self
            .since
            .map_or(0, |start| block.end.saturating_sub(start) / 48);
        event
    }
}

#[derive(Clone, Copy)]
struct Block {
    previous: u64,
    start: u64,
    end: u64,
    muted: bool,
}

#[derive(Default)]
pub(super) struct Watch {
    stream: Track,
    recording: Track,
    revision: u64,
    through: u64,
}
impl Watch {
    pub(super) fn snapshot(&self) -> Status {
        Status {
            revision: self.revision,
            stream: self.stream.lane,
            recording: self.recording.lane,
        }
    }
    fn edit(&mut self, edit: Edit) -> Result<(u64, Option<Event>), &'static str> {
        let (expected, bus) = match edit {
            Edit::Set { expected, bus, .. } | Edit::Acknowledge { expected, bus, .. } => {
                (expected, bus)
            }
        };
        if expected != self.revision {
            return Err("silence watch changed");
        }
        let next = expected.checked_add(1).ok_or("silence watch changed")?;
        let track = match bus {
            Bus::Stream => &mut self.stream,
            Bus::Recording => &mut self.recording,
        };
        let event = match edit {
            Edit::Set { seconds, .. } => {
                if !WINDOWS.contains(&seconds) {
                    return Err("invalid silence watch");
                }
                if track.lane.seconds == seconds {
                    return Ok((expected, None));
                }
                let closed = track.event(bus, Kind::Reset, self.through);
                track.reset(if seconds == 0 {
                    Phase::Off
                } else {
                    Phase::Inactive
                });
                track.lane.seconds = seconds;
                closed
            }
            Edit::Acknowledge { incident, .. } => {
                if track.lane.phase != Phase::Alert || track.lane.incidents != incident {
                    return Err("silence watch changed");
                }
                let ack = track.event(bus, Kind::Acknowledged, self.through);
                track.lane.phase = Phase::Acknowledged;
                ack
            }
        };
        self.revision = next;
        Ok((next, event))
    }
    fn observe<const N: usize>(
        &mut self,
        sample: u64,
        muted: bool,
        sending: bool,
        writing: Option<(u64, u64)>,
        peaks: [u16; 2],
    ) -> [Option<Event>; 2] {
        let block = Block {
            previous: self.through,
            start: sample,
            end: sample.saturating_add(N as u64),
            muted,
        };
        self.through = block.end;
        [
            self.stream
                .observe(Bus::Stream, block, sending.then_some((0, 0)), peaks[0]),
            self.recording
                .observe(Bus::Recording, block, writing, peaks[1]),
        ]
    }
}

impl Mixer {
    pub(crate) fn silence_status(&self) -> Status {
        self.watch.lock().unwrap().snapshot()
    }
    fn log_silence(&self, event: Event) {
        if let Some(log) = &self.history {
            log.observe(&json!({"silence_event":event}));
        }
    }
    pub(crate) fn edit_silence(&self, edit: Edit) -> Result<u64, &'static str> {
        let (revision, event) = self.watch.lock().unwrap().edit(edit)?;
        if let Some(event) = event {
            self.log_silence(event);
        }
        Ok(revision)
    }
}

impl Sources<'_> {
    pub(crate) fn observe_sound<const N: usize>(
        &self,
        sample: u64,
        mixed: &Outputs<N>,
        sending: bool,
        writing: Option<(u64, u64)>,
    ) {
        let events = self.mixer.watch.lock().unwrap().observe::<N>(
            sample,
            self.last.mute_all,
            sending,
            writing,
            [mixed.stream.meter.output, mixed.recording.meter.output],
        );
        for event in events.into_iter().flatten() {
            self.mixer.log_silence(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn set(w: &mut Watch, bus: Bus, seconds: u8) -> Option<Event> {
        w.edit(Edit::Set {
            expected: w.revision,
            bus,
            seconds,
        })
        .unwrap()
        .1
    }

    fn exercise<const N: usize>() {
        let mut w = Watch::default();
        let fps = 48000 / N;
        let mut at = 0u64;
        let mut block = |w: &mut Watch, peaks, rec| {
            let v = w.observe::<N>(at, false, true, rec, peaks);
            at += N as u64;
            v
        };
        let rec = Some((1, 1));
        for _ in 0..fps * 4 {
            assert_eq!(block(&mut w, [0, 0], rec), [None, None]);
        }
        assert_eq!(w.snapshot(), Status::default());
        set(&mut w, Bus::Stream, 3);
        set(&mut w, Bus::Recording, 5);
        for _ in 0..fps * 3 - 1 {
            assert_eq!(block(&mut w, [32, 33], rec), [None, None]);
        }
        assert_eq!(w.snapshot().stream.phase, Phase::Quiet);
        let event = block(&mut w, [32, 33], rec)[0].unwrap();
        assert!(event.valid());
        assert_eq!((event.since_48k, event.at_48k), (4 * 48000, 7 * 48000));
        assert_eq!(w.snapshot().recording.phase, Phase::Audible);
        let ack = Edit::Acknowledge {
            expected: 2,
            bus: Bus::Stream,
            incident: 1,
        };
        assert_eq!(w.edit(ack).unwrap().1.unwrap().kind, Kind::Acknowledged);
        assert!(w.edit(ack).is_err());
        assert!(
            w.edit(Edit::Set {
                expected: 3,
                bus: Bus::Stream,
                seconds: 4
            })
            .is_err()
        );
        assert_eq!(w.revision, 3);
        assert_eq!(block(&mut w, [4000, 0], rec), [None, None]);
        assert_eq!(block(&mut w, [0, 0], rec), [None, None]);
        assert_eq!(w.snapshot().stream.phase, Phase::Acknowledged);
        for _ in 0..fps / 5 - 1 {
            assert_eq!(block(&mut w, [33, 0], rec), [None, None]);
        }
        let recovered = block(&mut w, [33, 0], rec)[0].unwrap();
        assert!(recovered.valid());
        assert_eq!(recovered.kind, Kind::Recovered);
        for _ in 0..fps * 3 - 1 {
            block(&mut w, [0, 0], rec);
        }
        let again = block(&mut w, [0, 0], rec)[0].unwrap();
        assert_eq!(again.incident, 2);
        assert!(
            w.edit(Edit::Acknowledge {
                expected: 3,
                bus: Bus::Stream,
                incident: 1
            })
            .is_err()
        );
        assert_eq!(set(&mut w, Bus::Stream, 0).unwrap().kind, Kind::Reset);
        assert_eq!(w.snapshot().stream.phase, Phase::Off);
        let mut alert = None;
        for _ in 0..fps * 2 {
            if let Some(e) = block(&mut w, [0, 0], rec)[1] {
                assert!(alert.replace(e).is_none());
            }
        }
        let alert = alert.unwrap();
        assert_eq!(alert.bus, Bus::Recording);
        assert_eq!(alert.at_48k, 12 * 48000);
        assert_eq!(
            block(&mut w, [0, 0], None)[1].unwrap().kind,
            Kind::Interrupted
        );
        assert_eq!(w.snapshot().recording.phase, Phase::Inactive);
    }

    #[test]
    fn warning_and_recovery_follow_the_sample_clock_at_both_frame_rates() {
        exercise::<1920>();
        exercise::<1600>();
    }
    #[test]
    fn mute_disconnect_seek_and_new_recording_epochs_never_bridge_silence() {
        let mut w = Watch::default();
        set(&mut w, Bus::Stream, 3);
        set(&mut w, Bus::Recording, 3);
        let mut at = 0u64;
        for (muted, sending, run) in [
            (false, true, Some((1, 1))),
            (true, true, Some((1, 1))),
            (false, true, Some((1, 1))),
            (false, false, Some((1, 2))),
            (false, true, Some((2, 1))),
        ] {
            for _ in 0..74 {
                assert_eq!(
                    w.observe::<1920>(at, muted, sending, run, [0; 2]),
                    [None; 2]
                );
                at += 1920;
            }
        }
        at += 1920;
        for _ in 0..74 {
            assert_eq!(
                w.observe::<1920>(at, false, true, Some((2, 1)), [0; 2]),
                [None; 2]
            );
            at += 1920;
        }
        let start = w.observe::<1920>(at, false, true, Some((2, 1)), [0; 2]);
        assert!(
            start
                .iter()
                .all(|e| e.is_some_and(|e| e.valid() && e.kind == Kind::Opened))
        );
        let held = w.observe::<1920>(at + 1920, true, true, Some((2, 1)), [0; 2]);
        assert!(
            held.iter()
                .all(|e| e.is_some_and(|e| e.valid() && e.kind == Kind::Interrupted))
        );
        assert_eq!(w.snapshot().recording.phase, Phase::Muted);
    }
}

//! Bound the step at an operator interruption without reading another
//! sample from the discarded utterance. Only the role bus is touched.
use serde_json::{Value, json};
use std::time::Instant;

const SAMPLES: usize = 144; // 3 ms at 48 kHz

#[derive(Clone, Copy)]
pub(super) struct Request {
    id: u64,
    at: Instant,
    smooth: bool,
    operator: bool,
    had_audio: bool,
    team: Option<(i64, u64)>,
}

pub(super) struct Boundary {
    request: Request,
    sample: u64,
    previous: Option<i16>,
    length: usize,
}

impl Request {
    pub(super) fn new(id: u64, smooth: bool) -> Self {
        Self {
            id,
            at: Instant::now(),
            smooth,
            operator: smooth,
            had_audio: false,
            team: None,
        }
    }
    pub(super) fn id(self) -> u64 {
        self.id
    }
    pub(super) fn strengthen(&mut self, smooth: bool) {
        self.smooth &= smooth;
    }
    pub(super) fn superseded(mut self, id: u64, smooth: bool) -> Self {
        self.id = id;
        self.strengthen(smooth);
        self
    }
    pub(super) fn tag_team(&mut self, receipt: i64, turn: u64) {
        self.operator = false;
        self.team = Some((receipt, turn));
    }
    pub(super) fn boundary(self, sample: u64, previous: Option<i16>) -> Boundary {
        Boundary {
            request: self,
            sample,
            previous,
            length: 0,
        }
    }
}

impl Boundary {
    pub(super) fn matches(&self, pending: Option<Request>) -> bool {
        pending
            .is_some_and(|other| other.id == self.request.id && other.smooth == self.request.smooth)
    }
    pub(super) fn apply(&mut self, pcm: &mut [i16]) {
        let Some(value) = self.previous.filter(|v| *v != 0) else {
            return;
        };
        if !self.request.smooth || self.length != 0 || pcm.iter().any(|v| *v != 0) {
            return;
        }
        // A smoothstep ramp has zero slope at both ends. Starting at the
        // prior sample prevents a discontinuity even at full-scale extrema.
        let n = SAMPLES.min(pcm.len());
        if n < 2 {
            return;
        }
        for (i, out) in pcm[..n].iter_mut().enumerate() {
            let t = (n - 1 - i) as f64 / (n - 1) as f64;
            *out = (f64::from(value) * t * t * (3. - 2. * t)).round() as i16;
        }
        self.length = n;
    }
    /// A missed output tick cannot certify silence. Preserve whether the
    /// previous role block carried speech, but never replay its samples.
    pub(super) fn commit(
        self,
        pending: &mut Option<Request>,
        delivered: bool,
        audible: bool,
    ) -> Option<Value> {
        if !self.matches(*pending) || !delivered {
            if let Some(request) = pending {
                request.had_audio |= self.previous.is_some() || self.request.had_audio;
            }
            return None;
        }
        *pending = None;
        Some(self.receipt(audible))
    }
    fn receipt(self, audible: bool) -> Value {
        let release = if audible { self.length } else { 0 };
        let stop_us = self
            .request
            .at
            .elapsed()
            .as_micros()
            .min(u128::from(u64::MAX)) as u64;
        let sample_48k = self.sample + release as u64;
        let had_audio = self.request.had_audio || self.previous.is_some();
        let mut event = json!({"programme_silence":{
            "generation":self.request.id,"sample_48k":sample_48k,"operator":self.request.operator,
            "release_samples":release,"had_audio":had_audio,"stop_us":stop_us
        }});
        if let Some((receipt, turn)) = self.request.team {
            event["team_silence"] = json!(orange_program::team::answers::Silence {
                receipt,
                turn,
                sample_48k,
                had_audio,
                stop_us,
                encoded_at_ms: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .map(|d| d.as_millis() as u64),
                release_samples: release as u16
            });
        }
        event
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ramp_cannot_replay_words_overwrite_a_script_or_survive_hard_stop() {
        for v in [i16::MIN, -17340, -1, 1, 18340, i16::MAX] {
            let request = Request::new(7, true);
            let mut stop = request.boundary(1920, Some(v));
            let mut pcm = [0; 1920];
            stop.apply(&mut pcm);
            assert_eq!(pcm[0], v);
            assert!(
                pcm.windows(2)
                    .all(|p| p[1].unsigned_abs() <= p[0].unsigned_abs()
                        && p[1].abs_diff(p[0]) <= 345)
            );
            assert!(pcm[SAMPLES - 1..].iter().all(|v| *v == 0));
            assert!(stop.matches(Some(request)));
            assert!(!stop.matches(Some(Request::new(8, true))));
            assert!(!stop.matches(None));
            let row = stop.receipt(true);
            assert_eq!(row["programme_silence"]["sample_48k"], 2064);
            for (smooth, previous, seed) in [
                (false, Some(v), 0),
                (true, None, 0),
                (true, Some(0), 0),
                (true, Some(v), 21),
            ] {
                let mut boundary = Request::new(1, smooth).boundary(1, previous);
                let mut data = [seed; 1600];
                boundary.apply(&mut data);
                assert!(data.iter().all(|p| *p == seed));
                assert_eq!(
                    boundary.receipt(true)["programme_silence"]["release_samples"],
                    0
                );
            }
        }
    }

    #[test]
    fn a_missed_submission_preserves_a_team_stop_across_a_hard_takeover() {
        let mut request = Request::new(5, true);
        request.tag_team(17, 4);
        let mut late = request.boundary(1920, Some(2500));
        late.apply(&mut [0; 1920]);
        let mut pending = Some(request);
        assert!(late.commit(&mut pending, false, false).is_none());
        let earlier = pending.unwrap().boundary(3840, None);
        pending.as_mut().unwrap().strengthen(false);
        assert!(earlier.commit(&mut pending, true, true).is_none());
        let replacement = pending.take().unwrap().superseded(7, true);
        assert_eq!(replacement.at, request.at);
        pending = Some(replacement);
        let mut next = replacement.boundary(5760, None);
        let mut pcm = [0; 1920];
        next.apply(&mut pcm);
        assert_eq!(pcm, [0; 1920]);
        let event = next.commit(&mut pending, true, false).unwrap();
        let stop = &event["team_silence"];
        assert_eq!(stop["receipt"], 17);
        assert_eq!(stop["turn"], 4);
        assert_eq!(stop["release_samples"], 0);
        assert_eq!(stop["had_audio"], true);
        assert_eq!(stop["sample_48k"], 5760);
        assert_eq!(event["programme_silence"]["operator"], false);
        assert!(pending.is_none());
        assert!(
            replacement
                .boundary(7680, None)
                .commit(&mut pending, true, true)
                .is_none()
        );
    }

    #[test]
    fn repeated_stop_cannot_soften_an_emergency_cut() {
        let mut stop = Request::new(11, false);
        stop.strengthen(true);
        let mut boundary = stop.boundary(1600, Some(3200));
        let mut pcm = [0; 1600];
        boundary.apply(&mut pcm);
        assert_eq!(pcm, [0; 1600]);
        assert_eq!(
            boundary.receipt(true)["programme_silence"]["operator"],
            false
        );
    }

    #[test]
    fn independent_mic_and_background_continue_on_every_bus() {
        verify_mix::<1920>();
        verify_mix::<1600>();
    }
    fn verify_mix<const N: usize>() {
        use orange_program::mix::{InputBlock, Levels, Router};
        let mut router = Router::default();
        let mut levels = Levels::default();
        levels.routes.monitor.programme = true;
        levels.routes.monitor.microphone = true;
        levels.routes.monitor.presenter = true;
        levels.routes.recording.presenter = false;
        let mut changed = 0;
        for tick in 0..60 {
            let wave = |i: usize, hz: f64| {
                ((std::f64::consts::TAU * hz * ((tick * N + i) as f64 / 48000.)).sin() * 2300.)
                    .round() as i16
            };
            let bed = std::array::from_fn(|i| i32::from(wave(i, 500.)));
            let mic = InputBlock {
                pcm: std::array::from_fn(|i| wave(i, 900.)),
                consumed: N,
                queued: N,
                ..Default::default()
            };
            let mut role = [0; N];
            if tick % 2 == 0 {
                role.fill(7400);
            } else {
                Request::new(tick as u64, true)
                    .boundary((tick * N) as u64, Some(7400))
                    .apply(&mut role);
                changed += 1;
            }
            let out = router.mix(levels, &[bed; 3], Some(&role), &mic, &InputBlock::default());
            for i in 0..N {
                let other = bed[i] as i16 + mic.pcm[i];
                assert_eq!(out.stream.pcm[i], other + role[i]);
                assert_eq!(out.monitor.pcm[i], other + role[i]);
                assert_eq!(out.recording.pcm[i], other);
            }
        }
        assert_eq!(changed, 30);
    }
}

//! Bounded 48 kHz mono handoff shared by the two Apple input protocols.
//! A delegate is tied to one open attempt. Closing it fences late callbacks.
use super::{Buffer, Instant, MAX_FRAMES, Mutex, Weak};
use std::sync::Arc;

#[derive(Default)]
struct State {
    opened: bool,
    ended: Option<&'static str>,
    next: Option<i64>,
    last: Option<Instant>,
}
pub(super) struct Delivery {
    owner: Weak<Mutex<Buffer>>,
    state: Mutex<State>,
}
impl Delivery {
    pub fn new(owner: &Weak<Mutex<Buffer>>) -> Arc<Self> {
        Arc::new(Self {
            owner: owner.clone(),
            state: Default::default(),
        })
    }
    pub fn live(&self) -> bool {
        self.owner.strong_count() > 0
    }
    pub fn opened(&self) {
        let mut state = self.state.lock().unwrap();
        if state.ended.is_none()
            && !state.opened
            && let Some(slot) = self.owner.upgrade()
        {
            slot.lock().unwrap().opened();
            state.opened = true;
        }
    }
    pub fn check(&self) -> Result<Option<Instant>, &'static str> {
        let state = self.state.lock().unwrap();
        if let Some(error) = state.ended {
            Err(error)
        } else {
            Ok(state.last)
        }
    }
    pub fn close(&self, reason: &'static str) {
        let mut s = self.state.lock().unwrap();
        s.ended.get_or_insert(reason);
    }
    pub fn submit(&self, pts: i64, samples: &[f32], now: Instant) {
        if samples.is_empty() || samples.len() > MAX_FRAMES {
            self.close("采集音频块长度不正确");
            return;
        }
        let mut state = self.state.lock().unwrap();
        if !state.opened || state.ended.is_some() {
            return;
        }
        let Some(slot) = self.owner.upgrade() else {
            return;
        };
        let Some(next) = pts.checked_add(samples.len() as i64) else {
            state.ended = Some("采集音频时标溢出");
            return;
        };
        // Small timestamp quantisation errors are normal. On a real jump
        // discard queued audio and signal the mixer to clear the delay line.
        let reset = state.next.is_some_and(|prev| prev.abs_diff(pts) > 960);
        state.next = Some(next);
        state.last = Some(now);
        let mut pcm = [0i16; MAX_FRAMES];
        for (dst, &v) in pcm.iter_mut().zip(samples) {
            *dst = if v.is_finite() {
                (v.clamp(-1., 1.) * 32768.).round() as i16
            } else {
                0
            };
        }
        slot.lock()
            .unwrap()
            .submit(&pcm[..samples.len()], now, reset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Track;
    use orange_program::monitor_feed::SAMPLES;
    #[test]
    fn discontinuities_flush_audio_and_a_closed_delegate_stays_silent() {
        let track = Track(Default::default());
        let sink = Delivery::new(&Arc::downgrade(&track.0));
        let now = Instant::now();
        assert!(sink.live());
        sink.submit(0, &[0.5; SAMPLES], now);
        assert!(track.0.lock().unwrap().data.is_empty());
        sink.opened();
        sink.submit(0, &[0.5; SAMPLES * 2], now);
        let first = track.read_block::<SAMPLES>();
        assert!(first.reset && first.pcm.iter().all(|v| *v == 16384));
        sink.submit(24000, &[-0.25; SAMPLES * 2], now);
        let changed = track.read_block::<SAMPLES>();
        assert!(changed.reset && changed.pcm.iter().all(|v| *v == -8192));
        sink.close("ended");
        track.clear();
        sink.submit(60000, &[0.7; SAMPLES * 2], now);
        assert_eq!(sink.check(), Err("ended"));
        assert!(track.0.lock().unwrap().data.is_empty());
        drop(track);
        assert!(!sink.live());
    }
    #[test]
    fn floating_input_rejects_nonfinite_and_overlong_packets() {
        let track = Track(Default::default());
        let sink = Delivery::new(&Arc::downgrade(&track.0));
        sink.opened();
        sink.submit(
            12,
            &[1., -2., f32::NAN, f32::INFINITY, -0.5],
            Instant::now(),
        );
        assert_eq!(
            track
                .0
                .lock()
                .unwrap()
                .data
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            [32767, -32768, 0, 0, -16384]
        );
        sink.submit(17, &[0.; MAX_FRAMES + 1], Instant::now());
        assert!(sink.check().is_err());
    }
}

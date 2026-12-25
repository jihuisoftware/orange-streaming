//! Per-reader clock recovery after conversion to 48 kHz. Device and shared
//! producer buffers are never retimed. The programme supplies the reference
//! clock, including for 30 fps when a block is 1,600 samples.
use orange_program::{mix::InputClock, monitor_feed::RATE};
use std::collections::VecDeque;

const LIMIT: f64 = 1500.0;
const SLEW: i32 = 150;
#[derive(Default)]
pub(super) struct Recovery {
    size: usize,
    phase: u32,
    ppm: i32,
    ticks: usize,
    sum: u64,
    target: Option<f64>,
    filtered: f64,
    integral: f64,
}

impl Recovery {
    pub fn correction(&self) -> i32 {
        self.ppm
    }
    fn observe(&mut self, n: usize, depth: usize, reserve: usize) {
        self.ticks += 1;
        self.sum += depth as u64;
        // Learn the normal backlog, not the instantaneous size of one packet.
        // Four seconds of priming also keeps the short continuity probe exact.
        let seconds = if self.target.is_none() { 4 } else { 1 };
        if self.ticks * n < seconds * RATE as usize {
            return;
        }
        let mean = self.sum as f64 / self.ticks as f64;
        self.ticks = 0;
        self.sum = 0;
        let Some(target) = self.target else {
            self.target = Some(mean.clamp(reserve as f64, (reserve + 1440) as f64));
            return;
        };
        self.filtered += 0.5 * (mean - target - self.filtered);
        // Ignore sub-millisecond phase noise. Integrate a persistent error
        // so a fast or slow device settles without regularly dropping blocks.
        let error = self.filtered - self.filtered.clamp(-48., 48.);
        self.integral = (self.integral + 0.12 * error).clamp(-LIMIT, LIMIT);
        let request = (3. * error + self.integral).clamp(-LIMIT, LIMIT).round() as i32;
        self.ppm += (request - self.ppm).clamp(-SLEW, SLEW);
    }
    pub fn plan(&mut self, n: usize, queued: usize, reserve: usize) -> (InputClock, usize) {
        if self.size != n {
            *self = Self {
                size: n,
                ..Default::default()
            };
        }
        self.observe(n, queued - n, reserve);
        let clock = InputClock {
            phase: self.phase,
            ppm: self.ppm,
        };
        let (consumed, phase) = clock.position(n);
        // A shortage is never stretched into a synthetic block. Leave
        // underrun and reconnection handling to the existing input buffer.
        if clock != InputClock::default()
            && (consumed > queued || clock.position(n - 1).0 + 1 >= queued)
        {
            self.phase = 0;
            return (InputClock::default(), n);
        }
        self.phase = phase;
        (clock, consumed)
    }
}

pub(super) fn render<const N: usize>(
    src: &mut VecDeque<i16>,
    out: &mut [i16; N],
    clock: InputClock,
    count: usize,
) {
    if clock == InputClock::default() {
        for (dst, v) in out.iter_mut().zip(src.drain(..count)) {
            *dst = v;
        }
        return;
    }
    for (i, dst) in out.iter_mut().enumerate() {
        let (at, rem) = clock.position(i);
        let a = i64::from(src[at]);
        let b = i64::from(src[at + 1]);
        let unit = InputClock::UNIT as i64;
        let weighted = a * unit + (b - a) * i64::from(rem);
        *dst = ((weighted + weighted.signum() * (unit / 2)) / unit) as i16;
    }
    src.drain(..count);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Buffer, MAX_FRAMES};
    use std::time::{Duration, Instant};

    // Cumulative input as complete 10 ms device packets, with +/-4 ms jitter.
    fn available(tick: usize, n: usize, reserve: usize, ppm: i32) -> usize {
        let jitter = (tick * 113 % 385) as i64 - 192;
        let produced = ((tick as i64 + 1) * n as i64 * (1_000_000 + i64::from(ppm))) / 1_000_000;
        ((produced + reserve as i64 + 720 + jitter) / 480 * 480) as usize
    }

    #[test]
    fn nominal_blocks_remain_bit_exact_and_gaps_clear_clock_state() {
        let now = Instant::now();
        let mut b = Buffer::default();
        let pcm: [i16; 1920] = std::array::from_fn(|i| i as i16);
        b.submit(&pcm, now, false);
        for _ in 0..250 {
            b.submit(&pcm, now, false);
            let block = b.read_block::<1920>(now);
            assert_eq!(block.pcm, pcm);
            assert_eq!(block.clock, InputClock::default());
        }
        b.submit(&[321; 480], now, false);
        for _ in 0..100 {
            b.submit(&pcm, now, false);
            b.read_block::<1920>(now);
        }
        assert!(b.recovery.correction() > 0);
        let silence = b.read_block::<1920>(now + Duration::from_millis(161));
        assert_eq!(silence.pcm, [0; 1920]);
        assert!(silence.reset);
        b.submit(&[-256; 3840], now + Duration::from_millis(170), true);
        let fresh = b.read_block::<1920>(now + Duration::from_millis(170));
        assert_eq!(fresh.clock, InputClock::default());
        assert_eq!(fresh.pcm, [-256; 1920]);
        assert!(fresh.reset);
    }

    #[test]
    fn clock_uses_only_available_samples_and_limits_slew() {
        for sign in [-1, 1] {
            let mut state = Recovery::default();
            let mut previous = 0;
            for tick in 0..1500 {
                let n = 1600;
                let depth = if tick < 120 {
                    2400
                } else if sign > 0 {
                    5100
                } else {
                    200
                };
                let (clock, consumed) = state.plan(n, n + depth, n);
                assert!((clock.ppm - previous).abs() <= SLEW);
                previous = clock.ppm;
                assert!(clock.ppm.abs() <= 1500 && consumed.abs_diff(n) <= 3);
            }
            assert_eq!(previous, sign * 1500);
            for extra in 0..5 {
                let mut src = VecDeque::from(vec![i16::MIN; 1600 + extra]);
                let (clock, count) = state.plan(1600, src.len(), 1600);
                let mut pcm = [0; 1600];
                render(&mut src, &mut pcm, clock, count);
                assert_eq!(pcm, [i16::MIN; 1600]);
            }
        }
    }

    #[test]
    #[ignore = "accelerated four-hour device clock model, no physical devices"]
    fn four_hour_queue_model() {
        for fps in [25, 30] {
            let n = 48000 / fps;
            for reserve in [n / 2, n.max(1920), n.max(2880), n.max(3840)] {
                for ppm in [-1000, -250, 0, 250, 1000] {
                    let mut control = Recovery::default();
                    let mut read = 0;
                    let mut bounds = (usize::MAX, 0);
                    let mut max_ppm = 0;
                    let mut uncorrected = None;
                    for tick in 0..fps * 14400 {
                        let available = available(tick, n, reserve, ppm);
                        let depth = available.checked_sub(read).unwrap();
                        assert!(
                            (n..=MAX_FRAMES).contains(&depth),
                            "tick {tick} at {ppm}: {depth}"
                        );
                        if uncorrected.is_none()
                            && !(tick * n + n..=tick * n + MAX_FRAMES).contains(&available)
                        {
                            uncorrected = Some(tick / fps);
                        }
                        let (clock, consumed) = control.plan(n, depth, reserve);
                        max_ppm = max_ppm.max(clock.ppm.abs());
                        read += consumed;
                        bounds.0 = bounds.0.min(available - read);
                        bounds.1 = bounds.1.max(available - read);
                    }
                    let expected = 14400_i64 * 48000 * ppm as i64 / 1_000_000;
                    let actual = read as i64 - 14400_i64 * 48000;
                    println!(
                        "fps={fps} reserve={reserve} ppm={ppm} depth={bounds:?} corrected={actual} residual={} peak_ppm={max_ppm} raw_failure_s={uncorrected:?}",
                        actual - expected
                    );
                    assert_eq!(uncorrected.is_none(), ppm == 0);
                    assert!((actual - expected).abs() <= 480);
                    assert!(max_ppm <= 1500);
                }
            }
        }
    }
}

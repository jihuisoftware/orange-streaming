//! Accelerated sample-clock diagnostic. Never enumerates or opens an endpoint.
//! Each clock emits a 10 ms pulse at the midpoint of every device second.
use super::{Buffer, InputBlock, Instant};
use orange_program::mix::{Levels, Router};
use std::time::Duration;

const SECONDS: usize = 120;
pub struct ClockCheck {
    pub fps: usize,
    pub device_rate: usize,
    pub pulses: usize,
    pub abs_p95_samples: usize,
    pub peak_samples: usize,
    pub final_samples: i64,
    pub adjusted_samples: i64,
    pub peak_ppm: i32,
}

struct Device {
    buffer: Buffer,
    rate: usize,
    supplied: usize,
    high: bool,
    errors: Vec<i64>,
    peak_ppm: i32,
}
impl Device {
    fn new(rate: usize, shared: bool) -> Self {
        let mut buffer = Buffer {
            instance: shared.then_some(1),
            ..Default::default()
        };
        buffer.opened();
        Self {
            buffer,
            rate,
            supplied: 0,
            high: false,
            errors: Vec::with_capacity(SECONDS),
            peak_ppm: 0,
        }
    }
    fn next<const N: usize>(&mut self, tick: usize, now: Instant) -> InputBlock<N> {
        let reserve = if self.buffer.instance.is_some() {
            N
        } else {
            N / 2
        };
        // Deliver only complete packets. Vary callback time by up to 4 ms.
        let jitter = (tick * 113 % 385) as i64 - 192;
        let available =
            (((tick + 1) * N * self.rate / 48000 + reserve + 720) as i64 + jitter) as usize;
        while self.supplied + 480 <= available {
            let mut pcm = [0; 480];
            let start = self.supplied % self.rate;
            let pulse = self.rate / 2;
            if start < pulse + 480 && start + 480 > pulse {
                pcm[pulse.saturating_sub(start)..(pulse + 480 - start).min(480)].fill(12000);
            }
            self.buffer.submit(&pcm, now, false);
            self.supplied += 480;
        }
        let block = self.buffer.read_block(now);
        self.peak_ppm = self.peak_ppm.max(self.buffer.recovery.correction().abs());
        block
    }
    fn inspect<const N: usize>(&mut self, tick: usize, out: &[i16; N]) {
        for (i, &value) in out.iter().enumerate() {
            let high = value >= 6000;
            if high && !self.high {
                let ideal = self.errors.len() * 48000 + 24000;
                self.errors.push((tick * N + i) as i64 - ideal as i64);
            }
            self.high = high;
        }
    }
    fn finish(self, fps: usize) -> Result<ClockCheck, &'static str> {
        if self.errors.len() != SECONDS || self.buffer.gaps != 0 || self.buffer.dropped != 0 {
            return Err("模拟声卡出现采样缺口或脉冲丢失");
        }
        let mut abs: Vec<_> = self
            .errors
            .iter()
            .map(|n| n.unsigned_abs() as usize)
            .collect();
        abs.sort_unstable();
        let peak_samples = abs[SECONDS - 1];
        let abs_p95_samples = abs[(SECONDS * 95).div_ceil(100) - 1];
        let final_samples = self.errors[SECONDS - 1];
        if peak_samples > 960
            || abs_p95_samples > 480
            || final_samples.abs() > 480
            || self.peak_ppm > 1500
            || self.buffer.adjusted.signum() != (self.rate as i64 - 48000).signum()
        {
            return Err("模拟声卡校正量或混音脉冲偏差超出范围");
        }
        Ok(ClockCheck {
            fps,
            device_rate: self.rate,
            pulses: SECONDS,
            abs_p95_samples,
            peak_samples,
            final_samples,
            adjusted_samples: self.buffer.adjusted,
            peak_ppm: self.peak_ppm,
        })
    }
}

fn pair<const N: usize>(shared: bool) -> Result<[ClockCheck; 2], &'static str> {
    let fps = 48000 / N;
    let mut mic = Device::new(48048, shared);
    let mut system = Device::new(47952, shared);
    let mut router = Router::default();
    let mut settings = Levels::default();
    settings.routes.stream.system = false;
    settings.routes.recording.microphone = false;
    settings.routes.monitor.microphone = false;
    settings.routes.monitor.system = false;
    let start = Instant::now();
    for tick in 0..fps * SECONDS {
        let now = start + Duration::from_secs_f64(tick as f64 / fps as f64);
        let a = mic.next::<N>(tick, now);
        let b = system.next::<N>(tick, now);
        let out = router.mix(settings, &[[0; N]; 3], None, &a, &b);
        if out.monitor.pcm.iter().any(|&v| v != 0) {
            return Err("模拟声卡监听隔离失败");
        }
        mic.inspect(tick, &out.stream.pcm);
        system.inspect(tick, &out.recording.pcm);
    }
    Ok([mic.finish(fps)?, system.finish(fps)?])
}

pub fn check_clocks() -> Result<[ClockCheck; 4], &'static str> {
    let [a, b] = pair::<1920>(false)?;
    let [c, d] = pair::<1600>(true)?;
    Ok([a, b, c, d])
}

#[test]
#[ignore = "simulate two minutes of opposite device clocks at each block size"]
fn two_independent_device_clocks() {
    for result in check_clocks().unwrap() {
        println!(
            "{} fps, device {} Hz, {} pulses, abs_p95={} peak={} final={} adjusted={} peak_ppm={}",
            result.fps,
            result.device_rate,
            result.pulses,
            result.abs_p95_samples,
            result.peak_samples,
            result.final_samples,
            result.adjusted_samples,
            result.peak_ppm
        );
    }
}

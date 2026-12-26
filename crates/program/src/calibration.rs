//! Measure the phase of the one-second flash / 1 kHz reference signal.
//! A positive offset means the tone arrived after the picture.
pub mod manual;
use crate::signal::SAMPLE_RATE;
use image::RgbaImage;
use serde::Serialize;

const SECOND: i64 = SAMPLE_RATE as i64;
pub const LIMIT: i64 = 120 * SECOND;
pub const FULL_LIMIT: i64 = 86400 * SECOND;
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Span {
    #[default]
    Quick,
    Full,
}
impl Span {
    pub fn limit(self) -> i64 {
        match self {
            Self::Quick => LIMIT,
            Self::Full => FULL_LIMIT,
        }
    }
}
const WINDOW: usize = 192;
const MIN_PAIRS: usize = 4;

#[derive(Clone, Debug, Serialize)]
pub struct Measurement {
    pub flash_sample: i64,
    pub offset_ms: f64,
}
#[derive(Clone, Debug, Serialize)]
pub struct Window {
    pub minute: u64,
    pub pairs: usize,
    pub missed: usize,
    pub median_ms: Option<f64>,
    pub abs_p95_ms: Option<f64>,
    pub min_ms: Option<f64>,
    pub max_ms: Option<f64>,
    pub beyond_100ms: usize,
}
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub minutes: Vec<Window>,
    pub duration_ms: u64,
    pub truncated: bool,
    pub flashes: usize,
    pub tones: usize,
    pub pairs: Vec<Measurement>,
    pub median_ms: f64,
    pub abs_p95_ms: f64,
    pub change_ms: Option<f64>,
    pub missing: usize,
}
#[derive(Default)]
pub struct Detector {
    span: Span,
    excessive: bool,
    flashes: Vec<i64>,
    tones: Vec<i64>,
    light: bool,
    pulse: Option<(i64, usize)>,
    bars: usize,
    total: usize,
}
fn colour(c: [u8; 4], expected: [u8; 3]) -> bool {
    c.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 52)
}
fn reference(frame: &RgbaImage) -> bool {
    let (w, h) = frame.dimensions();
    if w < 32 || h < 16 {
        return false;
    }
    let bars = [
        [225, 225, 225],
        [225, 225, 16],
        [16, 225, 225],
        [16, 225, 16],
        [225, 16, 225],
        [225, 16, 16],
        [16, 16, 225],
        [16, 16, 16],
    ];
    bars.into_iter()
        .enumerate()
        .all(|(i, rgb)| colour(frame.get_pixel((2 * i as u32 + 1) * w / 16, h / 3).0, rgb))
}
fn tone(samples: &[i16; WINDOW]) -> bool {
    let mut energy = 0.;
    let mut re = 0.;
    let mut im = 0.;
    static BASIS: std::sync::OnceLock<[(f64, f64); 48]> = std::sync::OnceLock::new();
    let basis = BASIS.get_or_init(|| {
        std::array::from_fn(|n| (n as f64 * std::f64::consts::TAU / 48.).sin_cos())
    });
    for (&s, &(a, b)) in samples.iter().zip(basis.iter().cycle()) {
        let f = f64::from(s);
        energy += f * f;
        re += f * a;
        im += f * b;
    }
    energy > 180. * 180. * WINDOW as f64 && 2. * (re * re + im * im) > 0.72 * energy * WINDOW as f64
}
fn median(values: &[f64]) -> f64 {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    (v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.
}
fn windows(pairs: &[Measurement], end: i64) -> Vec<Window> {
    const MINUTE: i64 = 60 * SECOND;
    let mut remaining = pairs;
    let mut minutes = Vec::new();
    for start in (0..end).step_by(MINUTE as usize) {
        let stop = (start + MINUTE).min(end);
        let index = remaining.partition_point(|m| m.flash_sample < stop);
        let (current, tail) = remaining.split_at(index);
        remaining = tail;
        let mut offsets: Vec<_> = current.iter().map(|m| m.offset_ms).collect();
        offsets.sort_by(f64::total_cmp);
        let mut abs: Vec<_> = offsets.iter().map(|m| m.abs()).collect();
        abs.sort_by(f64::total_cmp);
        // Global half-second margins exclude partial pulses, not the
        // individual minute boundaries. A gap must not compress the timeline.
        let lo = start.max(SECOND / 2);
        let hi = stop.min(end - SECOND / 2);
        let expected = ((hi + SECOND - 1) / SECOND - (lo + SECOND - 1) / SECOND).max(0) as usize;
        minutes.push(Window {
            minute: (start / MINUTE) as u64,
            pairs: current.len(),
            missed: expected.saturating_sub(current.len()),
            min_ms: offsets.first().copied(),
            max_ms: offsets.last().copied(),
            median_ms: (!offsets.is_empty()).then(|| median(&offsets)),
            abs_p95_ms: (!abs.is_empty()).then(|| abs[(abs.len() * 95).div_ceil(100) - 1]),
            beyond_100ms: abs.iter().filter(|v| **v > 100.).count(),
        });
    }
    minutes
}
impl Detector {
    pub fn new(span: Span) -> Self {
        Self {
            span,
            ..Self::default()
        }
    }
    fn within_limit(&mut self, pts: i64) -> bool {
        let limit = self.span.limit();
        if self.flashes.len() + self.tones.len() > (limit / SECOND * 4) as usize {
            self.excessive = true;
        }
        !self.excessive && (0..limit).contains(&pts)
    }
    pub fn video(&mut self, pts: i64, frame: &RgbaImage) {
        if !self.within_limit(pts) {
            return;
        }
        self.total += 1;
        if !reference(frame) {
            self.light = false;
            return;
        }
        self.bars += 1;
        let (w, h) = frame.dimensions();
        let white = [1, 3, 5, 7]
            .iter()
            .all(|n| colour(frame.get_pixel(n * w / 8, 15 * h / 16).0, [225; 3]));
        if white && !self.light {
            self.flashes.push(pts);
        }
        self.light = white;
    }
    /// Supply contiguous 40 ms blocks, padded with silence at stream gaps.
    pub fn audio(&mut self, pts: i64, pcm: &[i16; crate::monitor_feed::SAMPLES]) {
        for (i, s) in pcm.as_chunks::<WINDOW>().0.iter().enumerate() {
            let at = pts + (i * WINDOW) as i64;
            if !self.within_limit(at) {
                continue;
            }
            if tone(s) {
                let (_, count) = self.pulse.get_or_insert((at, 0));
                *count += 1;
            } else if let Some((first, count)) = self.pulse.take()
                && (5..=17).contains(&count)
            {
                self.tones.push(first);
            }
        }
    }
    pub fn finish(self, duration: i64) -> Result<Report, &'static str> {
        if self.excessive || duration <= 0 {
            return Err("同步信号数量异常或录像时长无效");
        }
        if self.total == 0 || self.bars * 10 < self.total * 9 || self.flashes.len() < MIN_PAIRS {
            return Err("未识别到足够的完整测试色条和白色闪帧，请录制至少 10 秒的全屏测试信号");
        }
        if self.tones.len() < MIN_PAIRS {
            return Err("未检测到足够的 1 kHz 同步提示音，请检查提示音开关、录制路由和静音状态");
        }
        let end = duration.min(self.span.limit());
        // Ignore both clipped edges of the recording. Match each onset at most
        // once. A one-hertz signal cannot disambiguate whole seconds.
        let interior = |t: i64| t >= SECOND / 2 && t < end - SECOND / 2;
        let mut next = 0usize;
        let mut pairs = vec![];
        for &f in self.flashes.iter().filter(|&&t| interior(t)) {
            while next < self.tones.len() && self.tones[next] < f - SECOND / 2 {
                next += 1;
            }
            if let Some(&t) = self.tones.get(next)
                && (t - f).abs() < SECOND / 2
            {
                pairs.push(Measurement {
                    flash_sample: f,
                    offset_ms: (t - f) as f64 / 48.,
                });
                next += 1;
            }
        }
        if pairs.len() < MIN_PAIRS
            || pairs
                .windows(2)
                .any(|w| w[1].flash_sample - w[0].flash_sample < SECOND * 8 / 10)
        {
            return Err("同步事件不足或间距异常，请使用连续完整的测试信号重录");
        }
        let offsets: Vec<_> = pairs.iter().map(|p| p.offset_ms).collect();
        let mut abs: Vec<_> = offsets.iter().map(|v| v.abs()).collect();
        abs.sort_by(f64::total_cmp);
        let n = offsets.len() / 3;
        let change_ms =
            (n >= 3).then(|| median(&offsets[offsets.len() - n..]) - median(&offsets[..n]));
        let expected = ((end - SECOND).max(0) / SECOND) as usize;
        let missing = expected
            .max(self.flashes.iter().filter(|&&t| interior(t)).count())
            .saturating_sub(pairs.len());
        let minutes = windows(&pairs, end);
        Ok(Report {
            minutes,
            duration_ms: (end / 48) as u64,
            truncated: duration > self.span.limit(),
            flashes: self.flashes.len(),
            tones: self.tones.len(),
            median_ms: median(&offsets),
            abs_p95_ms: abs[(abs.len() * 95).div_ceil(100) - 1],
            change_ms,
            missing,
            pairs,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::TestPattern;
    fn measure(offset: i64, step: i64, muted: bool, skip: bool) -> Result<Report, &'static str> {
        let pattern = TestPattern { tone: !muted };
        let mut detector = Detector::default();
        let mut img = RgbaImage::new(160, 90);
        for i in 0..30 * 25 {
            let at = i * 1920;
            pattern.paint_size((160, 90), at as u64, img.as_mut());
            detector.video(at, &img);
            let mut data = [0; 1920];
            let delay = offset + step * (at / SECOND);
            pattern.audio((at + SECOND - delay) as u64, &mut data);
            if skip && at / SECOND == 12 {
                data.fill(0);
            }
            detector.audio(at, &data);
        }
        detector.finish(30 * SECOND)
    }
    #[test]
    fn day_of_synthetic_events_preserves_empty_minutes_and_late_drift() {
        let mut d = Detector::new(Span::Full);
        for second in 0..86400 {
            let t = second * SECOND;
            d.total += 1;
            d.bars += 1;
            d.flashes.push(t);
            if (1500..1560).contains(&second) {
                continue;
            }
            d.tones.push(t + second / 600 * 48);
        }
        let r = d.finish(FULL_LIMIT).unwrap();
        assert_eq!(r.minutes.len(), 1440);
        assert_eq!(r.pairs.len(), 86339);
        assert_eq!(r.missing, 60);
        assert_eq!(r.minutes[25].pairs, 0);
        assert_eq!(r.minutes[25].missed, 60);
        assert!(r.minutes[25].median_ms.is_none());
        assert_eq!(r.minutes[1439].median_ms, Some(143.));
        assert_eq!(r.minutes[1439].beyond_100ms, 60);
        assert_eq!(r.minutes[0].missed, 0);
        assert!(!r.truncated);
    }
    #[test]
    fn measure_both_signs_changes_and_dropouts() {
        for ms in [-200, 0, 80, 240] {
            let result = measure(ms * 48, 0, false, false).unwrap();
            assert_eq!(result.median_ms, ms as f64);
            assert_eq!(result.abs_p95_ms, (ms as f64).abs());
            assert_eq!(result.change_ms, Some(0.));
            assert_eq!(result.pairs.len(), 29);
            assert_eq!(result.missing, 0);
        }
        let drift = measure(0, 4 * 48, false, true).unwrap();
        assert!(drift.change_ms.unwrap() >= 72.);
        assert_eq!(drift.missing, 1);
        assert!(measure(0, 0, true, false).is_err());
    }
    #[test]
    fn regular_music_and_non_reference_pictures_are_rejected() {
        let mut detector = Detector::default();
        for i in 0..300 {
            detector.video(
                i * 1920,
                &RgbaImage::from_pixel(80, 64, image::Rgba([230; 4])),
            );
            let pcm = std::array::from_fn(|n| {
                (12000. * (n as f64 * std::f64::consts::TAU / 96.).sin()) as i16
            });
            detector.audio(i * 1920, &pcm);
        }
        assert!(detector.tones.is_empty() && detector.finish(12 * SECOND).is_err());
    }
}

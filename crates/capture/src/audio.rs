//! Nonblocking programme inputs. One producer per explicitly selected endpoint.
#[cfg(any(windows, unix, test))]
mod check;
#[cfg(any(windows, unix, test))]
pub use check::{ClockCheck, check_clocks};
mod clock;
#[cfg(test)]
mod recenter;
use orange_program::mix::{InputBlock, InputClock};
use orange_program::monitor_feed::RATE;
use orange_program::monitor_feed::SAMPLES;
#[cfg(any(windows, unix, test))]
use std::sync::Weak;
#[cfg(any(windows, unix))]
pub(crate) mod relay;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
#[cfg(target_os = "macos")]
mod apple;
#[cfg(any(target_os = "macos", test))]
mod packets;
#[cfg(windows)]
mod wasapi;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Microphone,
    System,
}
pub type Devices = Vec<(String, String)>;
pub fn devices(kind: Kind) -> Result<Devices, &'static str> {
    #[cfg(windows)]
    {
        wasapi::devices(kind)
    }
    #[cfg(target_os = "macos")]
    {
        apple::devices(kind)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = kind;
        Err("当前系统尚未接入音频设备")
    }
}

const MAX_FRAMES: usize = SAMPLES * 4;
const MAX_AGE: Duration = Duration::from_millis(160);
// At both programme rates, a coalesced Mac delivery may arrive after
// two reads. Keep 80 ms in reserve within the same 160 ms ring.
fn shared_reserve(n: usize, mac: bool) -> usize {
    n.max(if mac { 3840 } else { 1920 })
}
#[derive(Default)]
struct Buffer {
    #[cfg(any(windows, unix))]
    change: Arc<tokio::sync::Notify>,
    // Total appended samples and continuity epoch are only used for
    // non-destructive reads from an elected producer's rolling window.
    total: u64,
    epoch: u64,
    instance: Option<u64>,
    opened: bool,
    reconnects: u64,
    // A healthy source may be intentionally drained on unlock. Preserve
    // this guard across that flush, but never across a real interruption.
    signal_live: bool,
    signal_breaks: u64,
    discontinuity: bool,
    data: VecDeque<i16>,
    recovery: clock::Recovery,
    adjusted: i64,
    last: Option<Instant>,
    longest_delivery: Duration,
    active: bool,
    error: Option<&'static str>,
    dropped: u64,
    recovery_dropped: u64,
    space_waits: u64,
    split_packets: u64,
    prefix_samples: u64,
    space_timeouts: u64,
    max_space_wait_us: u64,
    timeout_dropped: u64,
    gaps: u64,
}
impl Buffer {
    // IPC gaps are measured in wall time, not video frames. Keep at least
    // 40 ms of input behind the first complete block, including at 30 fps.
    // The direct device path has no extra producer process.
    fn reserve(&self, n: usize) -> usize {
        if self.instance.is_some() {
            shared_reserve(n, cfg!(target_os = "macos"))
        } else {
            n / 2
        }
    }
    fn signal(&self) {
        #[cfg(any(windows, unix))]
        self.change.notify_waiters();
    }
    #[cfg(any(windows, unix, test))]
    fn opened(&mut self) {
        if self.opened {
            self.reconnects += 1;
        }
        self.epoch = self.epoch.wrapping_add(1);
        self.opened = true;
        self.error = None;
        self.discontinuity = true;
        self.signal();
    }
    fn break_signal(&mut self) {
        if std::mem::take(&mut self.signal_live) {
            self.signal_breaks = self.signal_breaks.saturating_add(1);
        }
    }
    fn fresh(&self, now: Instant) -> bool {
        self.last
            .is_some_and(|t| now.saturating_duration_since(t) <= MAX_AGE)
    }
    fn disconnected(&mut self, reason: &'static str) -> bool {
        self.signal_live = false;
        self.data.clear();
        self.last = None;
        self.active = false;
        self.discontinuity = true;
        self.instance = None;
        self.epoch = self.epoch.wrapping_add(1);
        self.error = Some(if self.opened {
            "音频中断，正在重连原设备"
        } else {
            reason
        });
        self.signal();
        self.opened
    }
    #[cfg(any(windows, unix, test))]
    fn submit(&mut self, samples: &[i16], now: Instant, reset: bool) {
        if let Some(previous) = self.last
            && !reset
        {
            self.longest_delivery = self
                .longest_delivery
                .max(now.saturating_duration_since(previous));
        }
        if reset
            || self
                .last
                .is_some_and(|last| now.saturating_duration_since(last) > MAX_AGE)
        {
            self.break_signal();
            self.data.clear();
            self.epoch = self.epoch.wrapping_add(1);
            self.active = false;
            self.discontinuity = true;
        }
        self.total = self.total.wrapping_add(samples.len() as u64);
        self.last = Some(now);
        let excess = (self.data.len() + samples.len()).saturating_sub(MAX_FRAMES);
        self.dropped += excess as u64;
        if excess > 0 {
            self.break_signal();
            self.discontinuity = true;
        }
        self.data.drain(..excess.min(self.data.len()));
        self.data
            .extend(&samples[samples.len().saturating_sub(MAX_FRAMES)..]);
        self.signal();
    }
    #[cfg(test)]
    fn block(&mut self, now: Instant) -> [i16; SAMPLES] {
        self.take_block(now)
    }
    #[cfg(test)]
    fn take_block<const N: usize>(&mut self, now: Instant) -> [i16; N] {
        self.read_block(now).pcm
    }
    fn read_block<const N: usize>(&mut self, now: Instant) -> InputBlock<N> {
        self.read_with_reserve(now, self.reserve(N))
    }
    fn read_with_reserve<const N: usize>(&mut self, now: Instant, reserve: usize) -> InputBlock<N> {
        // After a shared reader overflows, the oldest end of the full ring
        // is already discontinuous. Resume at the usual lead so a small
        // burst cannot immediately overflow it again. Never trim startup,
        // a healthy full ring, an intentional flush or the producer window.
        if N > 0
            && self.instance.is_some()
            && self.active
            && self.discontinuity
            && !self.signal_live
            && self.data.len() == MAX_FRAMES
            && self.fresh(now)
        {
            let trim = MAX_FRAMES.saturating_sub(N.saturating_add(reserve));
            self.data.drain(..trim);
            self.dropped = self.dropped.saturating_add(trim as u64);
            self.recovery_dropped = self.recovery_dropped.saturating_add(trim as u64);
        }
        let queued = self.data.len();
        let mut block = InputBlock {
            queued,
            reset: self.discontinuity,
            ..Default::default()
        };
        if block.reset || !self.active {
            self.recovery = Default::default();
        }
        if N == 0 {
            return block;
        }

        if self.error.is_some() || !self.fresh(now) {
            self.break_signal();
            self.active = false;
            self.data.clear();
            self.discontinuity = true;
            block.reset = true;
            self.recovery = Default::default();
            return block;
        }
        if !self.active && self.data.len() < N + reserve {
            return block;
        }
        self.active = queued >= N;
        // Silence and partial reads must not consume the reset intended
        // for the first complete block after an interruption.
        self.discontinuity = !self.active;
        let (timing, count) = if self.active {
            self.signal_live = true;
            let plan = self.recovery.plan(N, queued, reserve);
            self.adjusted += plan.1 as i64 - N as i64;
            plan
        } else {
            self.break_signal();
            self.gaps += 1;
            block.reset = true;
            self.recovery = Default::default();
            (InputClock::default(), queued)
        };
        clock::render(&mut self.data, &mut block.pcm, timing, count);
        if self.instance.is_some() && count > 0 {
            self.signal();
        }
        block.clock = timing;
        block.consumed = count;
        block
    }
}

// Carry the fractional source position across WASAPI packet boundaries.
#[cfg(any(windows, test))]
#[derive(Default)]
struct Resampler {
    previous: Option<f32>,
    next: u64,
}
#[cfg(any(windows, test))]
impl Resampler {
    fn push(&mut self, sample: f32, rate: u32, output: &mut Vec<i16>) {
        let Some(prev) = self.previous.replace(sample) else {
            return;
        };
        while self.next < u64::from(RATE) {
            let a = self.next as f32 / RATE as f32;
            output.push(((prev + (sample - prev) * a) * 32768.).round() as i16);
            self.next += u64::from(rate);
        }
        self.next -= u64::from(RATE);
    }
}

/// A private finite microphone gesture. Acquire only the explicitly selected
/// endpoint and drain its native 48 kHz mono packets without a playback clock.
/// The audio is never published to the shared preview or programme readers.
pub fn question(
    device: String,
    held: impl Fn() -> bool,
    peak: impl FnMut(u16),
) -> Result<Vec<i16>, &'static str> {
    if device.is_empty() || !held() {
        return Err("请选好麦克风并按住说话");
    }
    let track = Track::start(Kind::Microphone, device)?;
    collect_question(track, held, peak)
}
fn collect_question(
    track: Track,
    held: impl Fn() -> bool,
    mut peak: impl FnMut(u16),
) -> Result<Vec<i16>, &'static str> {
    let start = Instant::now();
    let mut pcm = Vec::new();
    let mut epoch = None;
    let limit = RATE as usize * 30;
    while held() && start.elapsed() < Duration::from_secs(30) && pcm.len() < limit {
        let level = {
            let mut b = track.0.lock().unwrap();
            if b.error.is_some()
                || b.dropped > 0
                || b.reconnects > 0
                || epoch.is_some_and(|old| old != b.epoch)
            {
                return Err("提问麦克风中断，本次录音已丢弃");
            }
            if !held() {
                break;
            }
            let count = b.data.len().min(limit - pcm.len());
            if count == 0 {
                if b.last.unwrap_or(start).elapsed() > Duration::from_secs(3) {
                    return Err("没有收到麦克风音频，请检查设备和权限");
                }
                None
            } else {
                epoch = Some(b.epoch);
                let before = pcm.len();
                pcm.extend(b.data.drain(..count));
                pcm[before..].iter().map(|v| v.unsigned_abs()).max()
            }
        };
        if let Some(level) = level {
            peak(level);
        }
        std::thread::sleep(Duration::from_millis(6));
    }
    if pcm.len() < RATE as usize / 5 {
        return Err("请等到开始收音后再说话，至少说 0.2 秒");
    }
    Ok(pcm)
}

pub struct Track(Arc<Mutex<Buffer>>);
pub struct Health {
    /// Random lifetime identifier. Never the device ID or room secret.
    pub instance: Option<u64>,
    pub reconnects: u64,
    /// Continuity of an established PCM stream, even while the unlock
    /// flush is waiting for a new complete block and its reserve.
    pub signal_live: bool,
    pub signal_breaks: u64,
    pub state: &'static str,
    pub dropped: u64,
    /// Subset of dropped samples removed to restore a shared reader's reserve.
    pub recovery_dropped: u64,
    pub space_waits: u64,
    /// Subset of waits where part of an incoming packet was readable early.
    pub split_packets: u64,
    /// Samples admitted from those packets before waiting for the suffix.
    pub prefix_samples: u64,
    pub space_timeouts: u64,
    pub max_space_wait_us: u64,
    pub timeout_dropped: u64,
    pub gaps: u64,
    pub active: bool,
    pub buffered_ms: u64,
    pub correction_ppm: i32,
    pub adjusted_samples: i64,
}
impl Track {
    pub fn start_in(
        kind: Kind,
        device: String,
        scope: Option<&crate::Scope>,
    ) -> Result<Self, &'static str> {
        #[cfg(any(windows, unix))]
        if let Some(scope) = scope {
            return relay::subscribe(scope, relay::Endpoint::device(kind, device));
        }
        let _ = scope;
        Self::start(kind, device)
    }
    /// Deterministic PCM from a dedicated helper. This endpoint has no
    /// device field and cannot call any native acquisition API.
    #[cfg(any(windows, unix))]
    pub fn probe(scope: &crate::Scope) -> Result<Self, &'static str> {
        relay::subscribe(scope, relay::Endpoint::Probe {})
    }
    pub fn start(kind: Kind, device: String) -> Result<Self, &'static str> {
        let state = Arc::new(Mutex::new(Buffer {
            data: VecDeque::with_capacity(MAX_FRAMES),
            ..Default::default()
        }));
        let weak = Arc::downgrade(&state);
        let worker = std::thread::Builder::new()
            .name("programme-audio".to_owned())
            .spawn(move || {
                let mut attempt = 0;
                while weak.strong_count() > 0 {
                    #[cfg(windows)]
                    let result = wasapi::capture(kind, &device, &weak);
                    #[cfg(target_os = "macos")]
                    let result = apple::capture(kind, &device, &weak);
                    #[cfg(not(any(windows, target_os = "macos")))]
                    let result: Result<(), &'static str> = {
                        let _ = (kind, &device);
                        Err("当前系统尚未接入音频设备")
                    };
                    let Some(cell) = weak.upgrade() else { break };
                    let retry = {
                        let mut input = cell.lock().unwrap();
                        if input.last.is_some() {
                            attempt = 0;
                        }
                        #[cfg(target_os = "macos")]
                        if let Err(reason) = result
                            && apple::terminal(reason)
                        {
                            input.opened = false;
                        }
                        input.disconnected(result.err().unwrap_or("采集停止"))
                    };
                    drop(cell);
                    if !retry || !super::retry_after(&weak, attempt) {
                        break;
                    }
                    attempt = (attempt + 1).min(3);
                }
            })
            .map_err(|_| "创建音频线程失败")?;
        super::AUDIO_WORKERS.track(worker);
        Ok(Self(state))
    }
    pub fn read(&self) -> [i16; SAMPLES] {
        self.read_signal().0
    }
    pub fn read_signal(&self) -> ([i16; SAMPLES], bool) {
        let block = self.read_block::<SAMPLES>();
        (block.pcm, block.reset)
    }
    /// Commit a live replacement only when a fresh, complete block and its
    /// reserve are both available. Do not consume a partial candidate.
    pub fn first_block<const N: usize>(&self) -> Result<Option<InputBlock<N>>, &'static str> {
        let mut b = self.0.lock().unwrap();
        if let Some(reason) = b.error {
            return Err(reason);
        }
        let now = Instant::now();
        let reserve = b.reserve(N);
        if !b.opened
            || b.data.len() < N + reserve
            || b.last
                .is_none_or(|t| now.saturating_duration_since(t) > Duration::from_millis(160))
        {
            return Ok(None);
        }
        b.discontinuity = true;
        Ok(Some(b.read_block(now)))
    }
    pub fn read_block<const N: usize>(&self) -> orange_program::mix::InputBlock<N> {
        self.0.lock().unwrap().read_block(Instant::now())
    }
    pub fn clear(&self) {
        let mut b = self.0.lock().unwrap();
        b.data.clear();
        b.epoch = b.epoch.wrapping_add(1);
        b.active = false;
        b.discontinuity = true;
        b.signal();
    }
    /// Maximum observed inter-packet time, including a currently delayed packet.
    pub fn delivery_gap(&self) -> Duration {
        let b = self.0.lock().unwrap();
        b.longest_delivery
            .max(b.last.map_or(Duration::ZERO, |at| at.elapsed()))
    }
    pub fn health(&self) -> Health {
        let b = self.0.lock().unwrap();
        let recent = b.fresh(Instant::now());
        Health {
            signal_live: b.signal_live && recent,
            signal_breaks: b.signal_breaks,
            instance: b.instance,
            reconnects: b.reconnects,
            state: b.error.unwrap_or(if b.active && recent {
                "正在采集"
            } else {
                "等待声音"
            }),
            dropped: b.dropped,
            recovery_dropped: b.recovery_dropped,
            space_waits: b.space_waits,
            split_packets: b.split_packets,
            prefix_samples: b.prefix_samples,
            space_timeouts: b.space_timeouts,
            max_space_wait_us: b.max_space_wait_us,
            timeout_dropped: b.timeout_dropped,
            gaps: b.gaps,
            active: b.active && !b.discontinuity && recent,
            buffered_ms: b.data.len() as u64 * 1000 / u64::from(RATE),
            correction_ppm: if b.active && !b.discontinuity && recent {
                b.recovery.correction()
            } else {
                0
            },
            adjusted_samples: b.adjusted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signal_guard_counts_one_break_per_established_stream() {
        let mut b = Buffer::default();
        let now = Instant::now();
        b.opened();
        b.submit(&[1; 3840], now, false);
        assert_eq!(b.read_block::<1600>(now).consumed, 1600);
        assert!(b.signal_live);
        assert!(b.fresh(now + MAX_AGE));
        let stale = now + MAX_AGE + Duration::from_millis(1);
        assert_eq!(b.read_block::<1600>(stale).pcm, [0; 1600]);
        assert!(!b.signal_live);
        assert!(b.read_block::<1600>(stale).reset);
        assert_eq!(b.signal_breaks, 1);
        b.submit(&[2; 3840], stale, false);
        assert_eq!(b.read_block::<1600>(stale).pcm, [2; 1600]);
        assert_eq!(b.signal_breaks, 1);
        // New samples can arrive before the operator sees the old gap.
        let later = stale + MAX_AGE + Duration::from_millis(1);
        b.submit(&[3; 3840], later, false);
        assert_eq!(b.read_block::<1600>(later).pcm, [3; 1600]);
        assert_eq!(b.signal_breaks, 2);
        b.submit(&[4; MAX_FRAMES], later, false);
        assert!(!b.signal_live);
        assert_eq!(b.signal_breaks, 3);
    }
    #[test]
    fn private_utterance_stops_on_release_and_rejects_an_incomplete_gesture() {
        use std::sync::atomic::{AtomicBool, Ordering};
        for lost in [false, true] {
            let mut b = Buffer::default();
            b.opened();
            b.submit(&[140; 6000], Instant::now(), false);
            let track = Track(Arc::new(Mutex::new(b)));
            let shared = track.0.clone();
            let held = AtomicBool::new(true);
            let mut peaks = vec![];
            let pcm = collect_question(
                track,
                || held.load(Ordering::Acquire),
                |peak| {
                    peaks.push(peak);
                    if peaks.len() == 1 {
                        shared
                            .lock()
                            .unwrap()
                            .submit(&[-220; 6000], Instant::now(), lost);
                    } else {
                        held.store(false, Ordering::Release);
                        shared
                            .lock()
                            .unwrap()
                            .submit(&[1800; 2000], Instant::now(), false);
                    }
                },
            );
            if lost {
                assert!(pcm.is_err());
                assert_eq!(peaks, [140]);
            } else {
                let pcm = pcm.unwrap();
                assert_eq!(peaks, [140, 220]);
                assert_eq!(pcm.len(), 12000);
                assert_eq!(&pcm[..6000], &[140; 6000]);
                assert_eq!(&pcm[6000..], &[-220; 6000]);
            }
        }
    }
    #[test]
    fn delivery_time_records_late_packets_separately_from_reader_gaps() {
        let mut b = Buffer::default();
        b.opened();
        let start = Instant::now();
        for ms in [0, 10, 66, 76] {
            b.submit(&[10; 480], start + Duration::from_millis(ms), false);
        }
        assert_eq!(b.longest_delivery, Duration::from_millis(56));
        assert_eq!((b.gaps, b.dropped), (0, 0));
        b.submit(&[10; 480], start + Duration::from_millis(200), true);
        assert_eq!(b.longest_delivery, Duration::from_millis(56));
    }
    #[test]
    fn mac_startup_preserves_the_first_packets_through_a_ninety_ms_gap() {
        let mut b = Buffer {
            instance: Some(3),
            ..Default::default()
        };
        b.opened();
        let mut seen = vec![];
        let mut at = 0;
        let counter: Vec<_> = (1i16..=14400).collect();
        let origin = Instant::now();
        // A synthetic 30 fps input, matching the 76 ms initial residual
        // on a 60 ms lead and the observed near-90 ms delivery gap.
        for (ms, end, read) in [
            (0, 5280, true),
            (30, 5760, false),
            (33, 5760, true),
            (66, 5760, true),
            (100, 5760, true),
            (120, 10080, false),
            (133, 10080, true),
            (150, 11520, false),
            (166, 11520, true),
            (185, 13440, false),
            (200, 14400, true),
        ] {
            let now = origin + Duration::from_millis(ms);
            if end > at {
                b.submit(&counter[at..end], now, false);
                at = end;
            }
            if read {
                let block = b.read_with_reserve::<1600>(now, shared_reserve(1600, true));
                if block.consumed != 0 {
                    assert_eq!(block.consumed, 1600, "partial audio at {ms} ms");
                    seen.extend(block.pcm);
                } else {
                    assert_eq!(ms, 0);
                }
            }
        }
        assert_eq!(b.longest_delivery, Duration::from_millis(90));
        assert_eq!((b.gaps, b.dropped), (0, 0));
        assert_eq!(seen.len(), 9600);
        seen.extend(b.data);
        assert_eq!(seen, counter);
    }

    #[test]
    fn shared_thirty_fps_absorbs_coalesced_ten_ms_packets_without_inserting_silence() {
        let now = Instant::now();
        let mut b = Buffer {
            instance: Some(123),
            ..Default::default()
        };
        b.opened();
        let counter: Vec<_> = (1..=13000i16).collect();
        // Seven packets used to start the reader with 36.7 ms left.
        // At 100 ms exactly four 10 ms packets are late. With the old
        // reserve the fourth read would have received 1,440/1,600 samples.
        b.submit(&counter[..3360], now, false);
        let pending = b.read_block::<1600>(now);
        assert_eq!(pending.consumed, 0);
        assert_eq!(b.data.len(), 3360);
        let extra = b.reserve(1600).saturating_sub(2880);
        b.submit(
            &counter[3360..4800 + extra],
            now + Duration::from_millis(30),
            false,
        );
        let mut pcm = Vec::new();
        for (time, start, end) in [
            (33, 4800, 4800),
            (66, 4800, 4800),
            (100, 4800, 6240),
            (133, 6240, 9600),
            (166, 9600, 11520),
        ] {
            let at = now + Duration::from_millis(time);
            if start < end {
                b.submit(&counter[start + extra..end + extra], at, false);
            }
            let block = b.read_block::<1600>(at);
            assert_eq!(block.consumed, 1600);
            pcm.extend(block.pcm);
        }
        assert_eq!(pcm, counter[..8000]);
        assert_eq!((b.gaps, b.dropped), (0, 0));
        assert_eq!(
            b.reserve(1920),
            shared_reserve(1920, cfg!(target_os = "macos"))
        );
        b.instance = None;
        assert_eq!(b.reserve(1600), 800);
    }
    #[test]
    fn replacement_requires_fresh_reserve_and_no_partial_reads() {
        let reserve = shared_reserve(1600, cfg!(target_os = "macos"));
        let track = Track(Default::default());
        let now = Instant::now();
        {
            let mut b = track.0.lock().unwrap();
            b.opened();
            b.instance = Some(2);
            b.submit(&vec![42; 1599 + reserve], now, false);
        }
        assert!(track.first_block::<1600>().unwrap().is_none());
        assert_eq!(track.0.lock().unwrap().data.len(), 1599 + reserve);
        track.0.lock().unwrap().submit(&[42], now, false);
        let first = track.first_block::<1600>().unwrap().unwrap();
        assert_eq!(first.pcm, [42; 1600]);
        assert!(first.reset);
        let mut b = track.0.lock().unwrap();
        b.submit(
            &vec![44; 1600 + reserve],
            now - Duration::from_millis(400),
            true,
        );
        drop(b);
        assert!(track.first_block::<1600>().unwrap().is_none());
        track.0.lock().unwrap().disconnected("lost");
        assert!(track.first_block::<1600>().is_err());
    }
    #[test]
    fn disconnect_forgets_old_samples_and_restarts_only_after_successful_open() {
        let mut buffer = Buffer::default();
        let now = Instant::now();
        assert!(!buffer.disconnected("permission denied"));
        buffer.opened();
        buffer.submit(&[1000; SAMPLES * 3], now, false);
        assert_eq!(buffer.block(now), [1000; SAMPLES]);
        assert!(buffer.disconnected("unplugged"));
        assert!(buffer.data.is_empty() && !buffer.active && buffer.discontinuity);
        assert_eq!(buffer.block(now), [0; SAMPLES]);
        assert!(buffer.disconnected("not back yet"));
        buffer.opened();
        buffer.submit(&[-2400; SAMPLES * 2], now, false);
        assert_eq!(buffer.block(now), [-2400; SAMPLES]);
        assert_eq!(buffer.reconnects, 1);
        assert!(buffer.error.is_none());
    }
    #[test]
    fn rebuffering_retains_the_reset_until_the_first_complete_block() {
        let now = Instant::now();
        let mut b = Buffer::default();
        b.opened();
        b.submit(&[240; 3200], now, false);
        assert!(b.read_block::<1600>(now).reset);
        assert!(!b.read_block::<1600>(now).reset);
        assert!(b.read_block::<1600>(now).reset);
        assert_eq!(b.gaps, 1);
        b.submit(&[-12; 1600], now, false);
        let waiting = b.read_block::<1600>(now);
        assert!(waiting.reset && waiting.consumed == 0);
        b.submit(&[-12; 3200], now, false);
        let restarted = b.read_block::<1600>(now);
        assert!(restarted.reset && restarted.pcm == [-12; 1600]);
        assert!(!b.read_block::<1600>(now).reset);
    }
    #[test]
    fn three_channels_retain_expected_frequencies_independent_of_muting() {
        use orange_program::mix::{Levels, combine};
        let source = |hz: f64, rate: u32| {
            let mut resampler = Resampler::default();
            let mut samples = Vec::new();
            for n in 0..=rate / 10 {
                let input =
                    (f64::from(n) * hz * std::f64::consts::TAU / f64::from(rate)).sin() as f32;
                resampler.push(input * 0.125, rate, &mut samples);
            }
            let mut b = Buffer::default();
            let now = Instant::now();
            for packet in samples.chunks(317) {
                b.submit(packet, now, false);
            }
            b.block(now)
        };
        let role = source(1000., 48000);
        let mic = source(500., 44100);
        let desktop = source(2000., 96000);
        let amplitude = |pcm: &[i16], hz: f64| {
            let dot = pcm
                .iter()
                .enumerate()
                .map(|(i, &s)| {
                    f64::from(s) * (i as f64 * hz * std::f64::consts::TAU / 48000.).sin()
                })
                .sum::<f64>();
            dot * 2. / pcm.len() as f64
        };
        let mut f = Levels::default();
        f.microphone.percent = 50;
        f.system.percent = 25;
        let (pcm, m) = combine(f, &role, &mic, &desktop);
        assert!(!m.clipped);
        for (hz, wanted) in [(500., 2048.), (1000., 4096.), (2000., 1024.)] {
            assert!((amplitude(&pcm, hz) - wanted).abs() < 8.);
        }
        f.programme.muted = true;
        let (silent_role, _) = combine(f, &role, &mic, &desktop);
        assert!(amplitude(&silent_role, 1000.).abs() < 2.);
        assert!((amplitude(&silent_role, 500.) - 2048.).abs() < 8.);
        assert!((amplitude(&silent_role, 2000.) - 1024.).abs() < 8.);
    }
    #[test]
    fn packet_boundaries_do_not_accumulate_rate_error() {
        for rate in [16000, 44100, 48000, 96000] {
            let mut resampler = Resampler::default();
            let mut out = vec![];
            for n in 0..=rate {
                resampler.push(if n % 2 == 0 { 0.5 } else { -0.5 }, rate, &mut out);
            }
            assert_eq!(out.len(), 48000);
            assert_eq!(out[0], 16384);
        }
    }
    #[test]
    fn slow_consumption_discards_old_samples_and_stalls_insert_silence() {
        let mut b = Buffer::default();
        let now = Instant::now();
        b.submit(&[1; SAMPLES], now, false);
        b.submit(&[2; MAX_FRAMES], now, false);
        assert_eq!(b.dropped, SAMPLES as u64);
        assert_eq!(b.block(now), [2; SAMPLES]);
        assert_eq!(b.block(now + Duration::from_secs(1)), [0; SAMPLES]);
        b.submit(&[3; SAMPLES * 2], now + Duration::from_secs(2), true);
        assert_eq!(b.block(now + Duration::from_secs(2)), [3; SAMPLES]);
    }
}

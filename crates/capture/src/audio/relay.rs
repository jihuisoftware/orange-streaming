//! One 48 kHz ring per physical input. The producer never waits for a
//! subscriber. Each pull advances only that subscriber's cursor.
use super::{Buffer, Kind, MAX_AGE, MAX_FRAMES, Track};
use crate::{AUDIO_WORKERS, Scope};
use serde::{Deserialize, Serialize};
use std::{
    io,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    time::{sleep, timeout},
};

const DEADLINE: Duration = Duration::from_secs(1);
// A nominal 25 fps read already takes 40 ms. Allow half a tick of
// scheduling jitter without increasing the ring or extending MAX_AGE.
const SPACE_WAIT: Duration = Duration::from_millis(60);
const WAIT: u8 = 0;
const PCM: u8 = 1;
const RESET: u8 = 2;
const RETRY: u8 = 3;
const FAILED: u8 = 4;
// Keep the wire format independent of OS error text or device names.
const ERRORS: &[&str] = &[
    "音频输入不可用，请检查权限与设备后重新选择",
    "所选音频设备不可用",
    "设备类型不符",
    "无法激活音频设备，请检查权限",
    "无法初始化音频输入，请检查权限和占用",
    "无法启动所选音频设备",
    "麦克风未授权，请在系统设置中允许麦克风访问后重新选择",
    "系统音频未授权，请检查屏幕与系统音频录制权限后重新选择",
    "原麦克风不可用，请确认设备连接",
    "关联显示器已变化，请重新选择系统声音",
    "系统未提供 48 kHz 单声道浮点音频",
    "系统音频流已停止，请重新选择",
    "无法隔离工作台试听，请从 Orange Streaming.app 重新选择系统声音",
];
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "audio", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Endpoint {
    Microphone { device: String },
    System { device: String },
    Probe {},
}
impl Endpoint {
    pub(super) fn device(kind: Kind, device: String) -> Self {
        match kind {
            Kind::Microphone => Self::Microphone { device },
            Kind::System => Self::System { device },
        }
    }
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::Microphone { device } | Self::System { device } => {
                !device.trim().is_empty()
                    && device.len() <= 512
                    && !device.chars().any(char::is_control)
            }
            Self::Probe {} => true,
        }
    }
    pub(crate) fn open(&self) -> Result<Track, &'static str> {
        match self {
            Self::Microphone { device } => Track::start(Kind::Microphone, device.clone()),
            Self::System { device } => Track::start(Kind::System, device.clone()),
            Self::Probe {} => launch("audio-probe", probe),
        }
    }
}
type Owner = Weak<Mutex<Buffer>>;
// Only the synthetic device uses this clock. Every elapsed 10 ms produces
// exactly 480 samples, including after a late wake. No consumer can advance it.
fn probe(owner: Owner) {
    let mut n = 0u32;
    let result = run_probe_clock(|| {
        let Some(slot) = owner.upgrade() else {
            return false;
        };
        let pcm: [i16; 480] = std::array::from_fn(|_| {
            n = n % 30000 + 1;
            n as i16
        });
        let mut b = slot.lock().unwrap();
        if !b.opened {
            b.opened();
        }
        b.submit(&pcm, Instant::now(), false);
        true
    });
    if result.is_err()
        && let Some(slot) = owner.upgrade()
    {
        slot.lock().unwrap().disconnected("测试音频时钟无法运行");
    }
}

#[cfg(not(target_os = "macos"))]
fn run_probe_clock(mut publish: impl FnMut() -> bool) -> io::Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?
        .block_on(async {
            let mut next = tokio::time::Instant::now();
            loop {
                tokio::time::sleep_until(next).await;
                if !publish() {
                    return Ok(());
                }
                next += Duration::from_millis(10);
            }
        })
}

#[cfg(target_os = "macos")]
fn run_probe_clock(mut publish: impl FnMut() -> bool) -> io::Result<()> {
    use mach2::{
        kern_return::{KERN_ABORTED, KERN_SUCCESS},
        mach_time::*,
    };
    let mut scale = mach_timebase_info_data_t::default();
    // SAFETY: valid writable timebase storage, with no retained pointers.
    if unsafe { mach_timebase_info(&mut scale) } != KERN_SUCCESS
        || scale.numer == 0
        || scale.denom == 0
    {
        return Err(io::Error::other("invalid device clock"));
    }
    // Convert the full elapsed duration on each step. Mach ticks are not
    // necessarily nanoseconds on Apple Silicon.
    let origin = unsafe { mach_absolute_time() };
    let mut elapsed = 0u128;
    while publish() {
        elapsed += 10_000_000;
        let ticks = elapsed * u128::from(scale.denom) / u128::from(scale.numer);
        let deadline = origin
            .checked_add(u64::try_from(ticks).map_err(io::Error::other)?)
            .ok_or_else(|| io::Error::other("device clock overflow"))?;
        loop {
            // SAFETY: absolute deadline in the same timebase, no pointers.
            match unsafe { mach_wait_until(deadline) } {
                KERN_SUCCESS => break,
                KERN_ABORTED => continue,
                _ => return Err(io::Error::other("device timer interrupted")),
            }
        }
    }
    Ok(())
}
fn launch(name: &str, run: impl FnOnce(Owner) + Send + 'static) -> Result<Track, &'static str> {
    let slot = Arc::new(Mutex::new(Buffer::default()));
    let owner = Arc::downgrade(&slot);
    let worker = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            #[cfg(target_os = "macos")]
            crate::schedule_media_thread();
            run(owner)
        })
        .map_err(|_| "无法创建共享音频线程")?;
    AUDIO_WORKERS.track(worker);
    Ok(Track(slot))
}

#[derive(Default)]
struct Cursor {
    next: u64,
    epoch: u64,
}
struct Packet {
    status: u8,
    skipped: u64,
    pcm: Vec<i16>,
}
impl Packet {
    fn empty(status: u8) -> Self {
        Self {
            status,
            skipped: 0,
            pcm: vec![],
        }
    }
    fn failed(reason: &str) -> Self {
        Self::empty(FAILED + ERRORS.iter().position(|e| *e == reason).unwrap_or(0) as u8)
    }
}
impl Cursor {
    fn read(&mut self, b: &Buffer, fresh: bool, now: Instant) -> Packet {
        if let Some(reason) = b.error {
            return if b.opened {
                Packet::empty(RETRY)
            } else {
                Packet::failed(reason)
            };
        }
        if !b.opened {
            return Packet::empty(WAIT);
        }
        let behind = b.total.wrapping_sub(self.next);
        let broken = self.epoch != b.epoch;
        self.epoch = b.epoch;
        self.next = b.total;
        // An explicit local flush advances the cursor without declaring
        // a device fault. A producer reset racing the flush must still be
        // observable, even when both polls use the same broker ID.
        let overflow = behind > b.data.len() as u64;
        if fresh && !broken && !overflow && b.fresh(now) {
            return Packet::empty(PCM);
        }
        // First connection and unmute establish a new lower bound. A slow
        // peer jumps live, never draining old audio into its new timeline.
        if fresh || overflow || !b.fresh(now) {
            let mut p = Packet::empty(if fresh || broken || behind > 0 {
                RESET
            } else {
                PCM
            });
            if !fresh {
                p.skipped = behind;
            }
            return p;
        }
        let pcm = b
            .data
            .iter()
            .skip(b.data.len() - behind as usize)
            .copied()
            .collect();
        Packet {
            status: if broken { RESET } else { PCM },
            pcm,
            skipped: 0,
        }
    }
}
pub(crate) async fn serve(
    pipe: &mut (impl AsyncRead + AsyncWrite + Unpin),
    input: &Result<Track, &'static str>,
) -> io::Result<()> {
    let mut cursor = Cursor::default();
    let mut first = true;
    loop {
        let cmd = timeout(DEADLINE, pipe.read_u8()).await??;
        if !matches!(cmd, 1 | 2) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let start = Instant::now();
        let mut fresh = first || cmd == 2;
        first = false;
        let p = loop {
            let Ok(track) = input else {
                break Packet::empty(FAILED);
            };
            // Register under the same lock as the snapshot. A notification
            // between unlocking and the first poll cannot be lost.
            let (p, changed) = {
                let b = track.0.lock().unwrap();
                (
                    cursor.read(&b, fresh, Instant::now()),
                    b.change.clone().notified_owned(),
                )
            };
            fresh = false;
            if !p.pcm.is_empty()
                || p.status >= RESET
                || start.elapsed() >= Duration::from_millis(40)
            {
                break p;
            }
            let wait = Duration::from_millis(40).saturating_sub(start.elapsed());
            let _ = timeout(wait, changed).await;
        };
        let mut buf = Vec::with_capacity(11 + p.pcm.len() * 2);
        buf.push(p.status);
        buf.extend(p.skipped.to_le_bytes());
        buf.extend((p.pcm.len() as u16).to_le_bytes());
        buf.extend(p.pcm.iter().flat_map(|n| n.to_le_bytes()));
        timeout(DEADLINE, pipe.write_all(&buf)).await??;
        if p.status >= FAILED {
            // Named pipes discard unread bytes on close.
            let _ = timeout(Duration::from_millis(200), pipe.read_u8()).await;
            return Ok(());
        }
    }
}
async fn pull(pipe: &mut (impl AsyncRead + AsyncWrite + Unpin), fresh: bool) -> io::Result<Packet> {
    pipe.write_u8(if fresh { 2 } else { 1 }).await?;
    let status = pipe.read_u8().await?;
    let skipped = pipe.read_u64_le().await?;
    let len = usize::from(pipe.read_u16_le().await?);
    if len > MAX_FRAMES
        || (len != 0 && !matches!(status, PCM | RESET))
        || usize::from(status) >= ERRORS.len() + usize::from(FAILED)
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; 2 * len];
    pipe.read_exact(&mut bytes).await?;
    Ok(Packet {
        status,
        skipped,
        pcm: bytes
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect(),
    })
}
fn revision(owner: &Owner) -> Option<u64> {
    Some(owner.upgrade()?.lock().unwrap().epoch)
}
fn apply(b: &mut Buffer, p: Packet, id: u64, now: Instant) -> bool {
    match p.status {
        WAIT => {}
        RETRY => {
            b.opened = true;
            b.disconnected("音频中断，正在重连原设备");
        }
        PCM | RESET => {
            if b.instance != Some(id) {
                b.opened();
                b.instance = Some(id);
            }
            if p.status == RESET || p.skipped > 0 {
                b.break_signal();
            }
            b.dropped = b.dropped.saturating_add(p.skipped);
            if !p.pcm.is_empty() {
                b.submit(&p.pcm, now, p.status == RESET);
            } else if p.status == RESET {
                b.active = false;
                b.data.clear();
                b.last = None;
                b.discontinuity = true;
            }
        }
        code => {
            b.opened = false;
            b.disconnected(ERRORS[usize::from(code - FAILED)]);
            return false;
        }
    }
    true
}
async fn deliver(
    owner: &Owner,
    epoch: u64,
    id: u64,
    at: Instant,
    mut p: Packet,
    expected: &mut Option<u64>,
) -> bool {
    let received = Instant::now();
    let start = tokio::time::Instant::now();
    let deadline = start + SPACE_WAIT.min(MAX_AGE.saturating_sub(at.elapsed()));
    let mut waited = false;
    let mut prefix = 0usize;
    let mut timed_out = false;
    loop {
        let space = {
            let Some(shared) = owner.upgrade() else {
                return false;
            };
            let mut b = shared.lock().unwrap();
            if waited {
                b.max_space_wait_us = b.max_space_wait_us.max(start.elapsed().as_micros() as u64);
            }
            // clear() may have raced either the pull or the wait for room.
            if (epoch != b.epoch || at.elapsed() > MAX_AGE) && p.status < FAILED {
                *expected = None;
                // Never apply pre-flush samples. Still account for a fault
                // observed by the old pull before its cursor advanced.
                if epoch == b.epoch || matches!(p.status, RESET | RETRY) || p.skipped > 0 {
                    b.break_signal();
                }
                if epoch == b.epoch {
                    b.dropped = b
                        .dropped
                        // Only the unread end of a staged prefix remains
                        // in the ring. Never count already mixed samples.
                        .saturating_add(prefix.min(b.data.len()) as u64)
                        .saturating_add(p.pcm.len() as u64)
                        .saturating_add(p.skipped);
                }
                b.data.clear();
                b.active = false;
                b.discontinuity = true;
                return true;
            }
            // A burst can arrive just before the mixer consumes its next
            // block. Keep this one packet in flight without expanding the
            // ring, blocking the mixer or pulling another packet. Resets
            // and sustained overload still take the normal loss path.
            let excess = (b.data.len() + p.pcm.len()).saturating_sub(MAX_FRAMES);
            // Both first playback and an intentional flush wait for a full
            // block plus reserve. During a flush, signal_live survives only
            // while the original stream remains continuous. The epoch check
            // above excludes every packet requested before the flush.
            let initial = b.total == b.data.len() as u64
                && b.dropped == 0
                && b.gaps == 0
                && b.reconnects == 0;
            let filling = !b.active && (initial || b.signal_live);
            // A 30 fps read frees 1,600 samples, sometimes fewer than the
            // excess. Any further wake must share the same absolute deadline.
            if !timed_out
                && p.status == PCM
                && p.skipped == 0
                && (filling || (b.active && !b.discontinuity))
                && b.instance == Some(id)
                && (1..=super::SAMPLES).contains(&excess)
                && b.last
                    .is_some_and(|last| received.saturating_duration_since(last) <= MAX_AGE)
            {
                if !waited {
                    b.space_waits = b.space_waits.saturating_add(1);
                    // A coalesced pull can cross the priming threshold
                    // and overflow the ring in one step. Holding all of it
                    // leaves too little to read, so nobody can free space.
                    // Keep the usual whole-packet wait when the reader
                    // already has a full block and reserve on both hosts.
                    let free = MAX_FRAMES - b.data.len();
                    if free > super::SAMPLES {
                        prefix = free;
                        b.submit(&p.pcm[..prefix], received, false);
                        p.pcm.drain(..prefix);
                        b.split_packets = b.split_packets.saturating_add(1);
                        b.prefix_samples = b.prefix_samples.saturating_add(prefix as u64);
                    }
                }
                b.change.clone().notified_owned()
            } else {
                if timed_out {
                    b.space_timeouts = b.space_timeouts.saturating_add(1);
                }
                // Preserve the original arrival time even after a late wake.
                let before = b.dropped;
                if !apply(&mut b, p, id, received) {
                    return false;
                }
                if timed_out {
                    b.timeout_dropped = b
                        .timeout_dropped
                        .saturating_add(b.dropped.saturating_sub(before));
                }
                *expected = Some(b.epoch);
                return true;
            }
        };
        waited = true;
        timed_out = tokio::time::timeout_at(deadline, space).await.is_err();
    }
}

async fn listen(scope: &Scope, endpoint: &Endpoint, owner: &Owner) -> io::Result<()> {
    let (mut pipe, id) = crate::shared::sound_connection(scope, endpoint, owner).await?;
    let mut expected = None;
    while let Some(epoch) = revision(owner) {
        let at = Instant::now();
        let p = timeout(DEADLINE, pull(&mut pipe, expected != Some(epoch))).await??;
        let retry = p.status == RETRY;
        if !deliver(owner, epoch, id, at, p, &mut expected).await {
            break;
        }
        if retry {
            sleep(Duration::from_millis(50)).await;
        }
    }
    Ok(())
}
pub(super) fn subscribe(scope: &Scope, endpoint: Endpoint) -> Result<Track, &'static str> {
    if !endpoint.valid() {
        return Err("无效音频来源");
    }
    let scope = scope.clone();
    launch("audio-subscription", move |owner| {
        let mut attempt = 0;
        while owner.strong_count() > 0 {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .and_then(|rt| rt.block_on(listen(&scope, &endpoint, &owner)));
            if result.is_ok() {
                break;
            }
            let retry = {
                let Some(shared) = owner.upgrade() else { break };
                let mut b = shared.lock().unwrap();
                if b.last.is_some() {
                    attempt = 0;
                }
                b.disconnected("共享音频不可用，请检查采集程序或重新选择设备")
            };
            if !retry || !crate::retry_after(&owner, attempt) {
                break;
            }
            attempt = (attempt + 1).min(3);
        }
    })
}

#[cfg(test)]
mod rearm;
#[cfg(test)]
mod split;
#[cfg(test)]
mod tests {
    use super::*;

    fn packet(start: usize, end: usize) -> Packet {
        Packet {
            status: PCM,
            skipped: 0,
            pcm: (start..end).map(|v| v as i16).collect(),
        }
    }

    // Exercise the same 116 ms first read and 160-sample excess as the
    // Intel Mac failure. The intermediate burst pattern is synthetic.
    #[tokio::test]
    async fn a_burst_just_before_the_sixth_mix_keeps_every_sample() {
        let track = Track(Arc::default());
        let owner = Arc::downgrade(&track.0);
        let mut expected = None;
        let mut collected = Vec::new();
        let mut start = 0;
        for end in [7200, 8640, 10080, 12000, 13440] {
            assert!(
                deliver(
                    &owner,
                    revision(&owner).unwrap(),
                    71,
                    Instant::now(),
                    packet(start, end),
                    &mut expected
                )
                .await
            );
            collected.extend(track.read_block::<1600>().pcm);
            if start == 0 {
                assert_eq!(track.health().buffered_ms, 116);
            }
            start = end;
        }
        let pending = deliver(
            &owner,
            revision(&owner).unwrap(),
            71,
            Instant::now(),
            packet(start, 15840),
            &mut expected,
        );
        tokio::pin!(pending);
        let finished = tokio::select! {
            biased;
            result = &mut pending => {assert!(result);true},
            _ = tokio::task::yield_now()=>false,
        };
        collected.extend(track.read_block::<1600>().pcm);
        if !finished {
            assert!(pending.await);
        }
        assert_eq!(track.health().dropped, 0);
        assert_eq!(track.health().gaps, 0);
        assert_eq!(track.health().space_waits, 1);
        assert_eq!(track.health().space_timeouts, 0);
        collected.extend(track.0.lock().unwrap().data.iter().copied());
        assert_eq!(collected.len(), 15840);
        assert!(collected.iter().enumerate().all(|(i, n)| *n == i as i16));
    }

    #[tokio::test]
    async fn a_burst_before_the_first_mix_preserves_the_reset_and_start_of_speech() {
        let track = Track(Arc::default());
        let owner = Arc::downgrade(&track.0);
        let mut expected = None;
        let now = Instant::now();
        let mut first = packet(0, 7200);
        first.status = RESET;
        assert!(apply(&mut track.0.lock().unwrap(), first, 71, now));
        let pending = deliver(
            &owner,
            revision(&owner).unwrap(),
            71,
            now,
            packet(7200, 8160),
            &mut expected,
        );
        tokio::pin!(pending);
        tokio::select! {
            biased;
            _ = &mut pending => panic!("first 480 samples would be overwritten"),
            _ = tokio::task::yield_now() => {}
        }
        let block = track.read_block::<1600>();
        assert!(block.reset);
        assert_eq!(block.consumed, 1600);
        assert!(pending.await);
        let b = track.0.lock().unwrap();
        assert_eq!(
            (b.dropped, b.gaps, b.space_waits, b.space_timeouts),
            (0, 0, 1, 0)
        );
        assert_eq!(b.data.len(), 6560);
        assert!(
            block
                .pcm
                .iter()
                .chain(&b.data)
                .enumerate()
                .all(|(i, n)| *n == i as i16)
        );
    }

    #[tokio::test]
    async fn initial_pressure_does_not_preserve_speech_across_a_clear() {
        let track = Track(Arc::default());
        let owner = Arc::downgrade(&track.0);
        let now = Instant::now();
        assert!(apply(
            &mut track.0.lock().unwrap(),
            packet(0, 7200),
            71,
            now
        ));
        let epoch = revision(&owner).unwrap();
        let mut expected = Some(epoch);
        {
            let pending = deliver(&owner, epoch, 71, now, packet(7200, 8160), &mut expected);
            tokio::pin!(pending);
            tokio::select! {
                biased;
                _ = &mut pending => panic!("initial window did not wait"),
                _ = tokio::task::yield_now() => {}
            }
            track.clear();
            assert!(pending.await);
        }
        assert!(expected.is_none());
        assert_eq!(track.read_block::<1600>().pcm, [0; 1600]);
        let b = track.0.lock().unwrap();
        assert!(b.data.is_empty() && b.discontinuity);
    }

    fn active_track() -> Track {
        let track = Track(Arc::default());
        let mut b = track.0.lock().unwrap();
        assert!(apply(&mut b, packet(0, MAX_FRAMES), 71, Instant::now()));
        assert_eq!(b.read_block::<1600>(Instant::now()).consumed, 1600);
        drop(b);
        track
    }

    // Recreate the 0.2.76 Apple Silicon failure boundary from its counters,
    // not a trace of the device. The producer emits whole 480-sample packets.
    #[tokio::test(start_paused = true)]
    async fn a_late_mixer_after_17600_samples_can_absorb_a_640_sample_excess() {
        let track = active_track();
        let owner = Arc::downgrade(&track.0);
        let mut expected = None;
        let mut sent = MAX_FRAMES;
        let mut pcm: Vec<i16> = (0..1600).map(|n| n as i16).collect();
        for packets in [3, 3, 4, 3, 3, 4, 3, 3, 4, 3] {
            let end = sent + packets * 480;
            assert!(
                deliver(
                    &owner,
                    revision(&owner).unwrap(),
                    71,
                    Instant::now(),
                    packet(sent, end),
                    &mut expected
                )
                .await
            );
            pcm.extend(track.read_block::<1600>().pcm);
            sent = end;
        }
        assert_eq!(pcm.len(), 17600);
        assert_eq!(sent, 23520);
        let end = sent + 5 * 480;
        assert_eq!(
            track.0.lock().unwrap().data.len() + end - sent,
            MAX_FRAMES + 640
        );
        let pending = deliver(
            &owner,
            revision(&owner).unwrap(),
            71,
            Instant::now(),
            packet(sent, end),
            &mut expected,
        );
        tokio::pin!(pending);
        tokio::select! {
            biased;
            _=&mut pending=>panic!("producer did not wait for the mixer"),
            _=tokio::task::yield_now()=>{}
        }
        tokio::time::advance(Duration::from_micros(42_387)).await;
        tokio::select! {
            biased;
            _=&mut pending=>panic!("premature timeout, dropped {} samples",track.health().dropped),
            _=tokio::task::yield_now()=>{}
        }
        pcm.extend(track.read_block::<1600>().pcm);
        assert!(pending.await);
        let b = track.0.lock().unwrap();
        assert_eq!(
            (b.space_waits, b.space_timeouts, b.gaps, b.dropped),
            (1, 0, 0, 0)
        );
        assert_eq!((b.max_space_wait_us, b.timeout_dropped), (42_387, 0));
        pcm.extend(b.data.iter().copied());
        assert_eq!(pcm.len(), 25920);
        assert!(pcm.iter().enumerate().all(|(i, v)| *v == i as i16));
    }

    #[tokio::test(start_paused = true)]
    async fn a_second_read_can_free_the_remainder_within_the_original_wait() {
        let track = active_track();
        let owner = Arc::downgrade(&track.0);
        let mut expected = None;
        let pending = deliver(
            &owner,
            revision(&owner).unwrap(),
            71,
            Instant::now(),
            packet(MAX_FRAMES, MAX_FRAMES + 3520),
            &mut expected,
        );
        tokio::pin!(pending);
        tokio::select! {
            biased;
            _=&mut pending=>panic!("missing first wait"),
            _=tokio::task::yield_now()=>{}
        }
        tokio::time::advance(Duration::from_millis(12)).await;
        let first = track.read_block::<1600>();
        tokio::select! {
            biased;
            _=&mut pending=>panic!("320 samples still need space"),
            _=tokio::task::yield_now()=>{}
        }
        tokio::time::advance(Duration::from_millis(34)).await;
        let second = track.read_block::<1600>();
        assert!(pending.await);
        let b = track.0.lock().unwrap();
        assert_eq!(
            (b.space_waits, b.space_timeouts, b.dropped, b.gaps),
            (1, 0, 0, 0)
        );
        assert_eq!(b.max_space_wait_us, 46_000);
        assert_eq!(b.data.len(), 6400);
        assert!(
            first
                .pcm
                .iter()
                .chain(&second.pcm)
                .chain(&b.data)
                .enumerate()
                .all(|(i, v)| *v == (i + 1600) as i16)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn partial_space_does_not_restart_the_timer() {
        let track = active_track();
        let owner = Arc::downgrade(&track.0);
        let mut expected = None;
        let pending = deliver(
            &owner,
            revision(&owner).unwrap(),
            71,
            Instant::now(),
            packet(MAX_FRAMES, MAX_FRAMES + 3520),
            &mut expected,
        );
        tokio::pin!(pending);
        tokio::select! {
            biased;
            _=&mut pending=>panic!("missing first wait"),
            _=tokio::task::yield_now()=>{}
        }
        tokio::time::advance(Duration::from_millis(35)).await;
        let first = track.read_block::<1600>();
        assert_eq!(first.consumed, 1600);
        tokio::select! {
            biased;
            _=&mut pending=>panic!("320 samples still need space"),
            _=tokio::task::yield_now()=>{}
        }
        tokio::time::advance(Duration::from_millis(26)).await;
        tokio::select! {
            biased;
            ok=&mut pending=>assert!(ok),
            _=tokio::task::yield_now()=>panic!("partial read renewed deadline"),
        }
        let h = track.health();
        assert_eq!(
            (
                h.space_waits,
                h.space_timeouts,
                h.dropped,
                h.timeout_dropped
            ),
            (1, 1, 320, 320)
        );
        assert_eq!(h.max_space_wait_us, 61_000);
    }

    #[tokio::test(start_paused = true)]
    async fn original_pull_age_caps_the_space_wait() {
        let track = active_track();
        let owner = Arc::downgrade(&track.0);
        let mut expected = None;
        assert!(
            deliver(
                &owner,
                revision(&owner).unwrap(),
                71,
                Instant::now() - Duration::from_millis(135),
                packet(MAX_FRAMES, MAX_FRAMES + 1760),
                &mut expected
            )
            .await
        );
        let h = track.health();
        assert_eq!(
            (h.space_waits, h.space_timeouts, h.timeout_dropped),
            (1, 1, 160)
        );
        assert!(h.max_space_wait_us <= 26_000);
    }

    #[tokio::test]
    async fn a_stalled_reader_still_reports_loss_and_never_grows_the_ring() {
        let track = active_track();
        let owner = Arc::downgrade(&track.0);
        let mut expected = None;
        let burst = packet(MAX_FRAMES, MAX_FRAMES + 1760);
        let at = Instant::now();
        assert!(
            deliver(
                &owner,
                revision(&owner).unwrap(),
                71,
                at,
                burst,
                &mut expected
            )
            .await
        );
        let h = track.health();
        assert_eq!((h.space_waits, h.space_timeouts, h.dropped), (1, 1, 160));
        assert_eq!(h.timeout_dropped, 160);
        assert!(h.max_space_wait_us >= 59_000);
        let b = track.0.lock().unwrap();
        assert_eq!(b.data.len(), MAX_FRAMES);
        assert_eq!(b.data[0], 1760);
        assert!(b.discontinuity);
        assert!(b.last.unwrap().elapsed() >= Duration::from_millis(30));
    }

    #[tokio::test]
    async fn clear_during_pressure_cannot_restore_queued_speech() {
        let track = active_track();
        let owner = Arc::downgrade(&track.0);
        let epoch = revision(&owner).unwrap();
        let mut expected = Some(epoch);
        {
            let pending = deliver(
                &owner,
                epoch,
                71,
                Instant::now(),
                packet(MAX_FRAMES, MAX_FRAMES + 1760),
                &mut expected,
            );
            tokio::pin!(pending);
            tokio::select! {
                biased;
                _=&mut pending=>panic!("input did not wait for space"),
                _=tokio::task::yield_now()=>{}
            }
            // The consumer owns the reset. It must never wait on a reader
            // holding the lock or pick up an old packet after unmuting.
            track.clear();
            assert!(pending.await);
        }
        assert_eq!(expected, None);
        assert!(track.0.lock().unwrap().data.is_empty());
        assert_eq!(track.read_block::<1600>().pcm, [0; 1600]);
        assert_eq!(track.health().space_timeouts, 0);
        let fresh = Packet {
            status: RESET,
            skipped: 0,
            pcm: vec![47; 1600 + super::super::shared_reserve(1600, cfg!(target_os = "macos"))],
        };
        assert!(
            deliver(
                &owner,
                revision(&owner).unwrap(),
                71,
                Instant::now(),
                fresh,
                &mut expected
            )
            .await
        );
        assert_eq!(track.read_block::<1600>().pcm, [47; 1600]);
    }

    #[tokio::test]
    async fn waiting_subscriber_does_not_stop_the_shared_producer_or_sibling() {
        let track = active_track();
        let owner = Arc::downgrade(&track.0);
        let mut expected = None;
        let mut source = Buffer::default();
        source.opened();
        let mut air = Cursor::default();
        let mut other = Cursor::default();
        let now = Instant::now();
        source.submit(&packet(0, MAX_FRAMES).pcm, now, false);
        for cursor in [&mut air, &mut other] {
            assert_eq!(cursor.read(&source, true, now).status, RESET);
        }
        let burst = packet(MAX_FRAMES, MAX_FRAMES + 1760);
        source.submit(&burst.pcm, now, false);
        let pending = deliver(
            &owner,
            revision(&owner).unwrap(),
            71,
            now,
            air.read(&source, false, now),
            &mut expected,
        );
        tokio::pin!(pending);
        tokio::select! {
            biased;
            _=&mut pending=>panic!("expected pending audio"),
            _=tokio::task::yield_now()=>{}
        }
        assert_eq!(other.read(&source, false, now).pcm, burst.pcm);
        let tail = packet(MAX_FRAMES + 1760, MAX_FRAMES + 2240);
        source.submit(&tail.pcm, now, false);
        assert_eq!(other.read(&source, false, now).pcm, tail.pcm);
        assert_eq!(
            track.read_block::<1600>().pcm.as_slice(),
            packet(1600, 3200).pcm
        );
        assert!(pending.await);
        let next = air.read(&source, false, now);
        assert_eq!((next.status, next.skipped), (PCM, 0));
        assert_eq!(next.pcm, tail.pcm);
        assert_eq!(track.health().dropped, 0);
    }

    #[tokio::test]
    async fn discontinuities_and_large_bursts_bypass_the_wait() {
        for (status, samples, skipped) in [(RESET, 1760, 0), (PCM, 4000, 0), (PCM, 1760, 18)] {
            let track = active_track();
            let owner = Arc::downgrade(&track.0);
            let mut expected = None;
            let next = Packet {
                status,
                skipped,
                pcm: vec![-43; samples],
            };
            assert!(
                deliver(
                    &owner,
                    revision(&owner).unwrap(),
                    71,
                    Instant::now(),
                    next,
                    &mut expected
                )
                .await
            );
            let b = track.0.lock().unwrap();
            assert_eq!(b.space_waits, 0);
            if status == RESET {
                assert_eq!(b.data.len(), samples);
                assert!(b.data.iter().all(|n| *n == -43));
            } else {
                assert_eq!(b.dropped, (samples - 1600) as u64 + skipped);
                assert_eq!(b.data.len(), MAX_FRAMES);
            }
        }
    }

    #[test]
    fn explicit_drain_cannot_hide_overrun_or_stale_capture() {
        let mut source = Buffer::default();
        source.opened();
        let now = Instant::now();
        let mut cursor = Cursor::default();
        source.submit(&[7; 480], now, false);
        assert_eq!(cursor.read(&source, true, now).status, RESET);
        assert_eq!(cursor.read(&source, true, now).status, PCM);
        source.submit(&[9; MAX_FRAMES], now, false);
        source.submit(&[8; 480], now, false);
        assert_eq!(cursor.read(&source, true, now).status, RESET);
        assert_eq!(
            cursor
                .read(&source, true, now + MAX_AGE + Duration::from_millis(1))
                .status,
            RESET
        );
    }

    #[test]
    fn one_cursor_can_flush_and_fall_behind_without_affecting_the_other() {
        let mut source = Buffer::default();
        let now = Instant::now();
        source.opened();
        source.submit(&[1; 960], now, false);
        let mut slow = Cursor::default();
        let mut air = Cursor::default();
        assert!(air.read(&source, true, now).pcm.is_empty());
        assert!(slow.read(&source, true, now).pcm.is_empty());
        for n in 2..=21 {
            source.submit(&[n; 480], now, false);
            let p = air.read(&source, false, now);
            assert_eq!(p.status, PCM);
            assert_eq!(p.skipped, 0);
            assert_eq!(p.pcm, [n; 480]);
        }
        let gap = slow.read(&source, false, now);
        assert_eq!(gap.status, RESET);
        assert_eq!(gap.skipped, 9600);
        assert!(gap.pcm.is_empty());
        source.submit(&[22; 480], now, false);
        assert!(slow.read(&source, true, now).pcm.is_empty());
        assert_eq!(air.read(&source, false, now).pcm, [22; 480]);
        source.submit(&[23; 480], now, false);
        assert_eq!(slow.read(&source, false, now).pcm, [23; 480]);
        assert_eq!(air.read(&source, false, now).pcm, [23; 480]);
        source.submit(&[24; 480], now, false);
        let stale = air.read(&source, false, now + MAX_AGE + Duration::from_millis(1));
        assert!(stale.pcm.is_empty());
        assert_eq!(stale.status, RESET);
    }

    #[test]
    fn deliberate_drain_and_native_discontinuity_have_distinct_receipts() {
        let now = Instant::now();
        let mut producer = Buffer::default();
        let mut cursor = Cursor::default();
        let reader = Track(Arc::default());
        let send = |packet| assert!(apply(&mut reader.0.lock().unwrap(), packet, 71, now));
        let count = 1600 + reader.0.lock().unwrap().reserve(1600).max(3840);
        producer.opened();
        send(cursor.read(&producer, true, now));
        producer.submit(&vec![1; count], now, false);
        send(cursor.read(&producer, false, now));
        assert_eq!(reader.read_block::<1600>().pcm, [1; 1600]);
        reader.clear();
        send(cursor.read(&producer, true, now));
        assert!(reader.health().signal_live);
        assert_eq!(reader.health().signal_breaks, 0);
        assert_eq!(reader.read_block::<1600>().pcm, [0; 1600]);
        producer.submit(&vec![2; count], now, false);
        send(cursor.read(&producer, false, now));
        assert_eq!(reader.read_block::<1600>().pcm, [2; 1600]);
        assert_eq!(reader.health().signal_breaks, 0);
        // A reset at the producer can coincide with clearing the local queue.
        reader.clear();
        producer.submit(&[42; 480], now, true);
        send(cursor.read(&producer, true, now));
        let h = reader.health();
        assert_eq!(
            (h.instance, h.reconnects, h.signal_breaks, h.signal_live),
            (Some(71), 0, 1, false)
        );
        producer.submit(&vec![3; count], now, false);
        send(cursor.read(&producer, false, now));
        assert_eq!(reader.read_block::<1600>().pcm, [3; 1600]);
        assert!(reader.health().signal_live);
        producer.submit(&vec![4; count], now, true);
        send(cursor.read(&producer, false, now));
        assert_eq!(reader.read_block::<1600>().pcm, [4; 1600]);
        assert_eq!(reader.health().signal_breaks, 2);
    }

    #[test]
    fn interruption_silences_every_queue_and_revocation_is_terminal() {
        let mut source = Buffer::default();
        let now = Instant::now();
        source.opened();
        let mut cursor = Cursor::default();
        let mut client = Buffer::default();
        assert!(apply(&mut client, cursor.read(&source, true, now), 71, now));
        let reserve = client.reserve(1600);
        source.submit(&vec![213; 1600 + reserve], now, false);
        assert!(apply(
            &mut client,
            cursor.read(&source, false, now),
            71,
            now
        ));
        assert_eq!(client.take_block::<1600>(now), [213; 1600]);
        assert!(source.disconnected("unplugged"));
        assert!(apply(
            &mut client,
            cursor.read(&source, false, now),
            71,
            now
        ));
        assert_eq!(client.instance, None);
        assert_eq!(client.take_block::<1600>(now), [0; 1600]);
        assert!(client.discontinuity);
        source.opened();
        source.submit(&vec![-91; 1600 + reserve], now, false);
        assert!(apply(
            &mut client,
            cursor.read(&source, false, now),
            71,
            now
        ));
        assert_eq!(client.instance, Some(71));
        assert_eq!(client.reconnects, 1);
        assert_eq!(client.take_block::<1600>(now), [-91; 1600]);
        source.opened = false;
        source.disconnected("private OS message");
        assert!(!apply(
            &mut client,
            cursor.read(&source, false, now),
            71,
            now
        ));
        assert_eq!(client.error, Some(ERRORS[0]));
        assert!(client.data.is_empty() && !client.opened);
    }

    #[tokio::test]
    async fn rejects_malformed_headers_before_allocating_payload() {
        for (status, n) in [(255u8, 0u16), (PCM, u16::MAX), (RETRY, 123), (FAILED, 2)] {
            let (mut a, mut b) = tokio::io::duplex(32);
            a.write_u8(status).await.unwrap();
            a.write_u64_le(0).await.unwrap();
            a.write_u16_le(n).await.unwrap();
            assert_eq!(
                pull(&mut b, false).await.err().unwrap().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    #[test]
    fn probe_and_device_wire_schemas_are_disjoint() {
        assert!(serde_json::from_str::<Endpoint>(r#"{"audio":"probe","device":"fake"}"#).is_err());
        for id in ["", "  ", "audio\nother", &"x".repeat(513)] {
            assert!(!Endpoint::device(Kind::Microphone, id.to_owned()).valid());
        }
    }
}

//! Bounded, predecoded audio/video units at the programme rate. A scene consumes each media
//! layer once and shares the same image between all output canvases.
#[cfg(any(target_os = "macos", test))]
mod argb;
mod cue;
mod requests;
pub use cue::{Cue, CueRetirement};
use requests::Requests;
#[cfg(any(windows, target_os = "macos"))]
mod decoder;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(any(windows, target_os = "macos"))]
pub use decoder::{Review, ReviewFrame, SyncWindow, measure_sync, measure_sync_span};
use image::RgbaImage;
use orange_program::{
    mix::Delay,
    monitor_feed::SAMPLES,
    scene::{
        ImageStore, Scene,
        capture::Frames,
        media::{Clip, Playback, Transport},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, &'static str>;
/// Read only the first video sample of an imported MP4. Keep the validated
/// file pinned throughout the native read. No playback clock or audio reader
/// is started, and the bounded RGBA image can be shared by both canvases.
pub fn video_poster(
    store: &ImageStore,
    file: &orange_program::scene::media::MediaFile,
) -> Result<Arc<RgbaImage>> {
    if !file.format.video() {
        return Err("请使用 MP4 视频素材");
    }
    let _pin = store.open_clip(file)?;
    #[cfg(any(windows, target_os = "macos"))]
    {
        #[cfg(target_os = "macos")]
        use self::macos as backend;
        #[cfg(windows)]
        use self::windows as backend;
        #[cfg(windows)]
        let _runtime = windows::Runtime::start()?;
        let mut reader = backend::Reader::open_at(&store.media_path(file)?, backend::VIDEO, 0)?
            .ok_or("MP4 中没有可用视频轨道")?;
        let (_, sample) = reader.next()?.ok_or("没有可解码的视频帧")?;
        reader.rgba(&sample, 480)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    Err("当前平台不能读取视频首帧")
}

/// A range-aware transition poster must never reveal the original intro.
pub fn clip_poster(store: &ImageStore, clip: &Clip) -> Result<Arc<RgbaImage>> {
    if clip.trim.full() {
        return video_poster(store, &clip.file);
    }
    if !clip.file.format.video() {
        return Err("请使用 MP4 视频素材");
    }
    let _pin = store.open_clip(&clip.file)?;
    #[cfg(any(windows, target_os = "macos"))]
    {
        #[cfg(windows)]
        let _runtime = windows::Runtime::start()?;
        decoder::Decoder::for_clip(&store.media_path(&clip.file)?, clip, 480, SAMPLES)?.poster()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    Err("当前平台不能读取视频首帧")
}

struct Block {
    file_duration: u64,
    frame: Option<Arc<RgbaImage>>,
    has_audio: bool,
    pcm: [i16; SAMPLES],
    start: u64,
    duration: u64,
    run: u64,
}

#[cfg(any(windows, target_os = "macos"))]
fn decode(
    store: ImageStore,
    clip: Clip,
    samples: usize,
    max_edge: u32,
    requests: Arc<Requests>,
    tx: &mpsc::SyncSender<(u64, Result<Block>)>,
) -> Result<()> {
    let _pin = store.open_clip(&clip.file)?;
    let path = store.media_path(&clip.file)?;
    #[cfg(windows)]
    let _runtime = windows::Runtime::start()?;
    while let Some((epoch, initial)) = requests.latest() {
        let decode_selection = || -> Result<()> {
            let mut run = 0;
            let mut pos = initial;
            let mut tail: Option<Block> = None;
            while requests.current() == epoch {
                // Only the first pass starts at the selected position.
                // Subsequent loops need the original in point, including
                // any head samples used to complete a fractional block.
                let seek = if run == 0 { initial } else { 0 };
                let mut decoder =
                    decoder::Decoder::for_position(&path, &clip, max_edge, samples, seek)?;
                if let Some(mut last) = tail.take() {
                    decoder.head(&mut last.pcm[samples - pos as usize..samples])?;
                    if tx.send((epoch, Ok(last))).is_err() {
                        return Ok(());
                    }
                }
                while requests.current() == epoch {
                    let block = decoder.block(pos, run, samples)?;
                    pos += samples as u64;
                    let last = pos >= block.duration;
                    if last {
                        pos -= block.duration;
                        run += 1;
                        if pos > 0 {
                            tail = Some(block);
                            break;
                        }
                    }
                    if tx.send((epoch, Ok(block))).is_err() {
                        return Ok(());
                    }
                    if last {
                        break;
                    }
                }
            }
            Ok(())
        };
        if let Err(error) = decode_selection()
            && requests.current() == epoch
        {
            if tx.send((epoch, Err(error))).is_err() {
                break;
            }
            requests.wait_for_change(epoch);
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Selection {
    position: u64,
    file_duration: u64,
    duration: u64,
}
struct Player {
    max_edge: u32,
    samples: usize,
    clip: Clip,
    previous_sends: Option<[bool; 3]>,
    skip: [usize; 3],
    delay: Delay,
    audio: Box<[i16; SAMPLES]>,
    // The outgoing layout may read the incoming decoder for the duration
    // of a transition. Only the incoming player advances it.
    follow: Option<u32>,
    /// Image time can differ from the decoder's own position while
    /// following another layout across a transition.
    displayed_sample: Option<u64>,
    displayed_opacity: u32,
    fresh: bool,
    rx: Receiver<(u64, Result<Block>)>,
    requests: Arc<Requests>,
    seeking: Option<Selection>,
    current: Option<Block>,
    last_tick: Option<u64>,
    paused: bool,
    ended: bool,
    buffering: bool,
    peak: u16,
    failure: Option<&'static str>,
}
impl Drop for Player {
    fn drop(&mut self) {
        self.requests.stop();
    }
}
impl Player {
    fn new(store: &ImageStore, clip: &Clip, samples: usize, max_edge: u32) -> Result<Self> {
        Self::starting_at(store, clip, samples, max_edge, 0)
    }
    fn starting_at(
        store: &ImageStore,
        clip: &Clip,
        samples: usize,
        max_edge: u32,
        position: u64,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel(3);
        let requests = Arc::new(Requests::default());
        if position != 0 {
            requests.select(position);
        }
        let control = requests.clone();
        let folder = store.clone();
        let media = clip.clone();
        std::thread::Builder::new()
            .name("scene-decoder".into())
            .spawn(move || {
                #[cfg(any(windows, target_os = "macos"))]
                let result = decode(folder, media, samples, max_edge, control.clone(), &tx);
                #[cfg(not(any(windows, target_os = "macos")))]
                let result: Result<()> = {
                    let _ = (folder, media);
                    Err("本机尚未接入媒体解码器")
                };
                if let Err(error) = result {
                    let _ = tx.send((control.current(), Err(error)));
                }
            })
            .map_err(|_| "无法启动解码线程")?;
        Ok(Self {
            max_edge,
            samples,
            clip: clip.clone(),
            previous_sends: None,
            skip: [0; 3],
            delay: Delay::default(),
            audio: Box::new([0; SAMPLES]),
            follow: None,
            displayed_sample: None,
            displayed_opacity: 10_000,
            fresh: false,
            rx,
            requests,
            seeking: None,
            current: None,
            last_tick: None,
            paused: false,
            ended: false,
            buffering: true,
            peak: 0,
            failure: None,
        })
    }
    fn change(&mut self, action: Transport) {
        if match action {
            Transport::Volume { fader } => self.clip.audio.gain() == 0 || fader.gain() == 0,
            Transport::Repeat { .. } | Transport::Route { .. } => false,
            _ => true,
        } {
            self.delay.clear();
        }
        match action {
            Transport::Pause => {
                self.paused = true;
                // An empty queue means the *next* block is late. The current
                // decoded block is a valid pause point and no advance will
                // poll again until play. Initial loads and seeks have none.
                if self.current.is_some() {
                    self.buffering = false;
                }
            }
            Transport::Play if !self.ended => self.paused = false,
            Transport::Restart | Transport::Play => {
                self.requests.select(0);
                if self.seeking.is_some() {
                    self.failure = None;
                }
                self.seeking = None;
                self.displayed_sample = None;
                self.last_tick = None;
                self.current = None;
                self.paused = false;
                self.ended = false;
                self.buffering = true;
            }
            Transport::Volume { fader } => self.clip.audio = fader,
            Transport::Repeat { enabled } => self.clip.repeat = enabled,
            Transport::Route { sends } => self.clip.sends = sends,
        }
    }
    fn prepare_audio(&mut self, shared: Option<&Self>, ms: u16) {
        self.audio.fill(0);
        let (block, fresh, silent) = match shared {
            Some(p) => (
                p.current.as_ref(),
                p.fresh,
                p.paused || p.failure.is_some() || p.buffering,
            ),
            None => (
                self.current.as_ref(),
                self.fresh,
                self.paused || self.failure.is_some() || self.buffering,
            ),
        };
        if silent {
            self.delay.clear();
            return;
        }
        if fresh && let Some(block) = block {
            let n = if self.clip.repeat {
                self.samples
            } else {
                (block.duration - block.start).min(self.samples as u64) as usize
            };
            self.audio[..n].copy_from_slice(&block.pcm[..n]);
            self.clip.fades.audio.apply(
                &mut self.audio[..n],
                block.start,
                block.duration,
                block
                    .duration
                    .min(block.file_duration.saturating_sub(self.clip.trim.start())),
            );
        }
        // A natural end drains the remaining delayed samples. Pause, restart
        // and decoder failure discard only this source's pending audio.
        self.delay.apply(ms, &mut self.audio[..self.samples]);
    }
    fn poll(&mut self) -> Result<bool> {
        for _ in 0..5 {
            match self.rx.try_recv() {
                Ok((epoch, block)) if epoch == self.requests.current() => {
                    self.current = Some(block?);
                    self.seeking = None;
                    self.buffering = false;
                    return Ok(true);
                }
                Ok(_) => continue,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Err("媒体解码器已停止"),
            }
        }
        self.buffering = true;
        Ok(false)
    }
    fn advance(&mut self, tick: u64) -> Result<bool> {
        if self.failure.is_some() || self.ended {
            return Ok(false);
        }
        if self.paused {
            if self.current.is_none() {
                self.poll()?;
            }
            if self.last_tick.is_some() {
                self.last_tick = Some(tick);
            }
            return Ok(false);
        }
        if self.last_tick == Some(tick) {
            return Ok(false);
        }
        let steps = self
            .last_tick
            .map_or(1, |prev| tick.saturating_sub(prev).clamp(1, 4));
        let mut fresh = false;
        for _ in 0..steps {
            if let Some(block) = &self.current
                && self.last_tick.is_some()
                && !self.clip.repeat
                && block.start + self.samples as u64 >= block.duration
            {
                // A late decoder can leave multiple steps to consume. Publish
                // the final (possibly fractional) block once before hiding it.
                if fresh {
                    break;
                }
                self.ended = true;
                self.buffering = false;
                return Ok(false);
            }
            if (self.last_tick.is_some() || self.current.is_none()) && !self.poll()? {
                break;
            }
            self.last_tick = Some(tick);
            fresh = true;
        }
        Ok(fresh)
    }
    fn status(&self, layer: u32) -> Playback {
        let block = self.current.as_ref();
        let pending = self.seeking;
        Playback {
            fades: self.clip.fades,
            trim: self.clip.trim,
            file_duration: block.map_or_else(
                || pending.map_or(0, |s| s.file_duration),
                |b| b.file_duration,
            ),
            sends: Some(self.clip.sends),
            layer,
            format: self.clip.file.format,
            peak: self.peak,
            position: block.map_or_else(
                || pending.map_or(0, |s| s.position),
                |b| if self.ended { b.duration } else { b.start },
            ),
            duration: block.map_or_else(|| pending.map_or(0, |s| s.duration), |b| b.duration),
            paused: self.paused,
            finished: self.ended,
            loops: block.map_or(0, |b| b.run),
            buffering: self.buffering,
            repeat: self.clip.repeat,
            audio: self.clip.audio,
            error: self.failure.map(str::to_owned),
        }
    }
}

#[derive(Default)]
pub struct Players(BTreeMap<u32, Player>);
impl Players {
    pub fn sync(&mut self, store: &ImageStore, scene: &Scene) -> Result<()> {
        self.sync_profile(store, scene, &Default::default())
    }
    pub fn sync_profile(
        &mut self,
        store: &ImageStore,
        scene: &Scene,
        profile: &orange_program::video::Profile,
    ) -> Result<()> {
        self.sync_clips(store, scene, profile, None)
    }
    /// Match one preview decoder against an unsaved excerpt. The ordinary
    /// programme sync never sees this override. Keep all other clocks intact.
    pub fn sync_preview(
        &mut self,
        store: &ImageStore,
        scene: &Scene,
        trial: Option<(u32, &Clip)>,
    ) -> Result<()> {
        self.sync_clips(store, scene, &Default::default(), trial)
    }
    /// Drop queued frames for one layer even when applying exactly the
    /// range just rehearsed. Its replacement must start at the in point.
    pub fn discard_preview(&mut self, id: u32) {
        self.0.remove(&id);
    }
    fn sync_clips(
        &mut self,
        store: &ImageStore,
        scene: &Scene,
        profile: &orange_program::video::Profile,
        trial: Option<(u32, &Clip)>,
    ) -> Result<()> {
        let clips = || {
            scene.clips().map(|(id, original)| {
                let clip = trial
                    .filter(|(target, c)| *target == id && c.file == original.file)
                    .map_or(original, |(_, c)| c);
                (id, clip)
            })
        };
        let samples = profile.rate.samples();
        let max_edge = profile
            .resolution
            .size(orange_program::canvas::Canvas::Landscape)
            .0;
        self.0.retain(|id, p| {
            p.samples == samples
                && p.max_edge == max_edge
                && clips().any(|(i, clip)| *id == i && clip.source_key() == p.clip.source_key())
        });
        for (id, clip) in clips() {
            if let Some(player) = self.0.get_mut(&id) {
                player.clip.clone_from(clip);
            } else {
                self.0
                    .insert(id, Player::new(store, clip, samples, max_edge)?);
            }
        }
        Ok(())
    }
    pub fn prepare(&mut self, timeout: Duration) -> Result<()> {
        let end = Instant::now() + timeout;
        for player in self.0.values_mut() {
            loop {
                let (epoch, block) = player
                    .rx
                    .recv_timeout(end.saturating_duration_since(Instant::now()))
                    .map_err(|_| "媒体预加载超时")?;
                if epoch == player.requests.current() {
                    player.current = Some(block?);
                    player.seeking = None;
                    player.buffering = false;
                    break;
                }
            }
        }
        Ok(())
    }
    /// This is deliberately separate from the serialized live transport.
    /// Seek in original-file samples and hold until the operator resumes.
    pub fn seek_preview(&mut self, id: u32, clip: &Clip, source: u64) -> Result<()> {
        let player = self
            .0
            .get_mut(&id)
            .filter(|p| p.follow.is_none() && p.clip.source_key() == clip.source_key())
            .ok_or("预览素材已更改")?;
        let status = player.status(id);
        let range = status.source_range().ok_or("请等待预览素材加载完成")?;
        if !range.contains(&source) {
            return Err("请在素材播放区间内定位，不含出点");
        }
        let position = source - range.start;
        player.requests.select(position);
        player.seeking = Some(Selection {
            position,
            duration: status.duration,
            file_duration: status.file_duration,
        });
        player.current = None;
        player.displayed_sample = None;
        player.last_tick = None;
        player.paused = true;
        player.buffering = true;
        player.failure = None;
        player.ended = false;
        player.delay.clear();
        player.audio.fill(0);
        player.peak = 0;
        Ok(())
    }
    pub fn control(&mut self, id: u32, cmd: Transport) {
        if let Some(p) = self.0.get_mut(&id) {
            p.change(cmd);
        }
    }
    pub fn ready(&self) -> bool {
        self.0
            .values()
            .all(|p| p.current.is_some() && p.failure.is_none())
    }
    /// Emergency playback must never hold an old frame indefinitely when a
    /// decoder stops delivering blocks. Measure only the covered clock.
    pub fn backup_ready(&self, sample: u64) -> bool {
        self.ready()
            && self.0.values().all(|p| {
                !p.buffering
                    || p.last_tick.is_some_and(|tick| {
                        sample.saturating_sub(tick.saturating_mul(p.samples as u64)) < 24_000
                    })
            })
    }
    pub fn displayed_sample(&self, layer: u32) -> Option<u64> {
        self.0.get(&layer)?.displayed_sample
    }
    pub fn presentation(&self, layer: u32) -> (Option<u64>, u32) {
        self.0.get(&layer).map_or((None, 10_000), |p| {
            (p.displayed_sample, p.displayed_opacity)
        })
    }
    pub fn status_for(&self, layer: u32, clip: &Clip) -> Option<Playback> {
        self.0
            .get(&layer)
            .filter(|p| p.clip.source_key() == clip.source_key())
            .map(|p| p.status(layer))
    }
    pub fn statuses(&self) -> Vec<Playback> {
        self.0.iter().map(|(&id, p)| p.status(id)).collect()
    }
    /// Present only after native preparation. An audio track can start
    /// with silence, so its presence cannot be inferred from peaks.
    pub fn prepared_audio(&self, layer: u32) -> Option<bool> {
        self.0.get(&layer)?.current.as_ref().map(|b| b.has_audio)
    }
    pub fn continue_from(&mut self, previous: &mut Self) {
        for (&id, next) in &mut self.0 {
            let Some(old) = previous.0.values_mut().find(|old| {
                old.samples == next.samples
                    && old.max_edge == next.max_edge
                    && old.clip.source_key()==next.clip.source_key()
                    && old.clip.repeat == next.clip.repeat
                    && old.follow.is_none()
                    && !old.paused
                    && !old.ended
                    && !old.buffering
                    && old.failure.is_none()
                    // At a natural cut the final partial block was already
                    // sent, but advance() has not yet set ended. Do not hand
                    // that exhausted decoder to a fresh playlist entry.
                    && old.current.as_ref().is_some_and(|block|old.clip.repeat ||
                        block.start.saturating_add(old.samples as u64)<block.duration)
                    && old.last_tick.is_some()
            }) else {
                continue;
            };
            std::mem::swap(old, next);
            std::mem::swap(&mut old.clip, &mut next.clip);
            old.previous_sends = next.previous_sends;
            old.skip = next.skip;
            // Both layouts share decode position but may have different
            // fades. Start with identical delayed history on both sides.
            old.delay.copy_from(&next.delay);
            old.follow = Some(id);
        }
    }
    pub fn sample(&mut self, clock: u64, frames: &mut Frames, pcm: &mut [i16; SAMPLES]) {
        self.sample_with(clock, frames, pcm, None);
    }
    pub fn sample_with(
        &mut self,
        clock: u64,
        frames: &mut Frames,
        pcm: &mut [i16; SAMPLES],
        incoming: Option<&Self>,
    ) {
        let mut bus = pcm.map(i32::from);
        self.sample_bus(clock, frames, &mut bus, incoming, 0);
        *pcm = bus.map(|n| n.clamp(i16::MIN.into(), i16::MAX.into()) as i16);
    }
    pub fn sample_bus(
        &mut self,
        clock: u64,
        frames: &mut Frames,
        summed: &mut [i32; SAMPLES],
        incoming: Option<&Self>,
        delay_ms: u16,
    ) {
        self.sample_outputs(
            clock,
            frames,
            std::slice::from_mut(summed),
            incoming,
            delay_ms,
        );
    }
    pub fn sample_outputs<const N: usize>(
        &mut self,
        clock: u64,
        frames: &mut Frames,
        summed: &mut [[i32; N]],
        incoming: Option<&Self>,
        delay_ms: u16,
    ) {
        assert!(summed.len() <= 3);
        if self.0.is_empty() {
            return;
        }
        let mut heard = BTreeSet::new();
        for (&id, player) in &mut self.0 {
            debug_assert_eq!(player.samples, N);
            player.peak = 0;
            player.displayed_sample = None;
            let sends = player.clip.sends.destinations();
            if let Some(old) = player.previous_sends.replace(sends) {
                for n in 0..3 {
                    if !old[n] && sends[n] {
                        player.skip[n] = usize::from(delay_ms) * 48;
                    }
                }
            }
            let skip = player.skip.map(|n| n.min(N));
            player.skip = player.skip.map(|n| n.saturating_sub(N));
            frames.remove(&id);
            let tick = clock / N as u64;
            let shared = if let Some(other) = player.follow {
                let Some(shared) = incoming.and_then(|p| p.0.get(&other)) else {
                    continue;
                };
                Some(shared)
            } else {
                match player.advance(tick) {
                    Ok(fresh) => {
                        player.fresh = fresh;
                        None
                    }
                    Err(e) => {
                        player.failure = Some(e);
                        player.buffering = false;
                        continue;
                    }
                }
            };
            player.prepare_audio(shared, delay_ms);
            let source = shared.unwrap_or(&*player);
            let Some(block) = &source.current else {
                continue;
            };
            if source.failure.is_some() {
                continue;
            }
            if !(source.ended && player.clip.hide_at_end)
                && let Some(image) = &block.frame
            {
                frames.insert(id, image.clone());
            }
            let displayed = (!source.ended && block.frame.is_some())
                .then_some(player.clip.trim.start() + block.start);
            let fade = player.clip.fades.video;
            let opacity = if source.ended {
                if fade.out_ms > 0 { 0 } else { 10_000 }
            } else {
                fade.opacity(block.start, block.duration)
            };
            let gain = player.clip.audio.gain();
            if !source.paused
                && (!source.ended || player.audio.iter().any(|&s| s != 0))
                && gain != 0
            {
                let mut peak = 0;
                for (n, bus) in summed.iter_mut().enumerate() {
                    if !sends[n] || !heard.insert((n, player.clip.source_key())) {
                        continue;
                    }
                    for (out, &sample) in bus[skip[n]..].iter_mut().zip(&player.audio[skip[n]..]) {
                        let scaled = i32::from(sample) * gain / 100;
                        peak = peak.max(scaled.unsigned_abs() as u16);
                        *out += scaled;
                    }
                }
                player.peak = peak;
            }
            player.displayed_sample = displayed;
            player.displayed_opacity = opacity;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::scene::media::{Format, MediaFile};
    pub(super) fn track(repeat: bool) -> Player {
        let mut clip = Clip::new(MediaFile {
            digest: "f".repeat(64),
            format: Format::Mp4,
        });
        clip.repeat = repeat;
        let (tx, rx) = mpsc::sync_channel(5);
        let block = |run, start, value| Block {
            has_audio: true,
            pcm: [value; SAMPLES],
            start,
            run,
            duration: 2500,
            file_duration: 2500,
            frame: Some(Arc::new(RgbaImage::new(1, 1))),
        };
        for b in [block(0, 0, 10), block(0, 1920, 20), block(1, 1340, 30)] {
            tx.send((0, Ok(b))).unwrap();
        }
        tx.send((1, Ok(block(0, 0, 44)))).unwrap();
        Player {
            max_edge: 1280,
            samples: SAMPLES,
            clip,
            previous_sends: None,
            skip: [0; 3],
            delay: Delay::default(),
            audio: Box::new([0; SAMPLES]),
            follow: None,
            displayed_sample: None,
            displayed_opacity: 10_000,
            fresh: false,
            rx,
            requests: Arc::new(Requests::default()),
            seeking: None,
            current: None,
            last_tick: None,
            paused: false,
            ended: false,
            buffering: true,
            peak: 0,
            failure: None,
        }
    }
    #[test]
    fn preview_seek_discards_both_stale_errors_and_stale_blocks() {
        let mut players = Players(BTreeMap::from([(1, track(false))]));
        let mut frames = Frames::new();
        let mut pcm = [0; SAMPLES];
        players.sample(0, &mut frames, &mut pcm);
        let clip = players.0[&1].clip.clone();
        let mut stale = clip.clone();
        stale.trim.start_ms = 100;
        assert!(players.seek_preview(1, &stale, 200).is_err());
        assert!(players.seek_preview(1, &clip, 2500).is_err());
        assert!(players.seek_preview(1, &clip, u64::MAX).is_err());
        assert_eq!(players.displayed_sample(1), Some(0));
        let (tx, rx) = mpsc::sync_channel(3);
        let p = players.0.get_mut(&1).unwrap();
        let late = p.rx.recv().unwrap();
        let mut current = p.rx.recv().unwrap().1.unwrap();
        current.start = 480;
        current.run = 0;
        p.rx = rx;
        players.seek_preview(1, &clip, 240).unwrap();
        players.seek_preview(1, &clip, 480).unwrap();
        assert!(!players.ready());
        assert!(players.displayed_sample(1).is_none());
        assert_eq!(players.0[&1].requests.latest(), Some((2, 480)));
        tx.send(late).unwrap();
        tx.send((1, Err("obsolete seek"))).unwrap();
        tx.send((2, Ok(current))).unwrap();
        pcm.fill(0);
        players.sample(1920, &mut frames, &mut pcm);
        assert_eq!(players.displayed_sample(1), Some(480));
        let status = players.status_for(1, &clip).unwrap();
        assert!(status.paused && !status.buffering && status.error.is_none());
        assert!(players.ready());
        assert_eq!(pcm, [0; SAMPLES]);
        players.sample(1920 * 20, &mut frames, &mut pcm);
        assert_eq!(players.displayed_sample(1), Some(480));
        players.control(1, Transport::Play);
        players.sample(1920 * 21, &mut frames, &mut pcm);
        assert_eq!(pcm, [30; SAMPLES]);
        assert_eq!(players.displayed_sample(1), Some(480));
        assert!(
            serde_json::from_str::<Transport>(r#"{"op":"seek_preview","sample":480}"#).is_err()
        );
    }

    #[test]
    fn while_seeking_other_layers_keep_playing_and_restart_supersedes_the_seek() {
        let mut other = track(true);
        other.clip.file.digest = "a".repeat(64);
        let mut players = Players(BTreeMap::from([(1, track(false)), (2, other)]));
        let clip = players.0[&1].clip.clone();
        let mut frames = Frames::new();
        let mut pcm = [0; SAMPLES];
        players.sample(0, &mut frames, &mut pcm);
        let (tx, rx) = mpsc::sync_channel(3);
        let p = players.0.get_mut(&1).unwrap();
        let first = p.current.as_ref().unwrap().start;
        assert_eq!(first, 0);
        let mut restarted = p.rx.recv().unwrap().1.unwrap();
        restarted.start = 0;
        p.rx = rx;
        players.seek_preview(1, &clip, 240).unwrap();
        pcm.fill(0);
        players.sample(1920, &mut frames, &mut pcm);
        assert_eq!(pcm, [20; SAMPLES]);
        assert!(!frames.contains_key(&1) && frames.contains_key(&2));
        assert!(players.statuses()[0].buffering);
        players.control(1, Transport::Restart);
        assert_eq!(players.0[&1].requests.latest(), Some((2, 0)));
        tx.send((1, Err("obsolete seek"))).unwrap();
        tx.send((2, Ok(restarted))).unwrap();
        pcm.fill(0);
        players.sample(3840, &mut frames, &mut pcm);
        assert_eq!(players.displayed_sample(1), Some(0));
        assert!(!players.statuses()[0].paused);
        assert_eq!(pcm, [50; SAMPLES]);
    }

    #[test]
    fn stalled_backup_expires_even_while_the_previous_picture_is_present() {
        let mut players = Players(BTreeMap::from([(1, track(true))]));
        let player = players.0.get_mut(&1).unwrap();
        let (tx, rx) = mpsc::sync_channel(1);
        player.current = Some(player.rx.recv().unwrap().1.unwrap());
        player.rx = rx;
        player.last_tick = Some(1);
        assert!(!player.advance(2).unwrap());
        assert!(players.ready());
        assert!(players.backup_ready(1920 + 23999));
        assert!(!players.backup_ready(1920 + 24000));
        let player = players.0.get_mut(&1).unwrap();
        let block = player.current.take().unwrap();
        tx.send((0, Ok(block))).unwrap();
        assert!(player.advance(15).unwrap());
        assert!(players.backup_ready(28800));
    }
    #[test]
    fn duplicated_file_deduplicates_per_bus_and_live_switch_fences_the_delay() {
        let mut players = Players(BTreeMap::from([(1, track(true)), (2, track(true))]));
        let mut sends = orange_program::scene::media::Sends {
            stream: false,
            ..Default::default()
        };
        players.control(1, Transport::Route { sends });
        players.control(2, Transport::Route { sends });
        let mut frames = Frames::new();
        let mut out = [[0; SAMPLES]; 3];
        players.sample_outputs(0, &mut frames, &mut out, None, 20);
        assert_eq!(out[0], [0; SAMPLES]);
        assert!(out[1][960..].iter().all(|&v| v == 10));
        assert_eq!(out[1], out[2]);
        sends.stream = true;
        sends.recording = false;
        players.control(1, Transport::Route { sends });
        out.fill([0; SAMPLES]);
        players.sample_outputs(1920, &mut frames, &mut out, None, 20);
        assert!(out[0][..960].iter().all(|&v| v == 0));
        assert!(out[0][960..].iter().all(|&v| v == 20));
        assert!(out[1][..960].iter().all(|&v| v == 10));
        assert!(out[1][960..].iter().all(|&v| v == 20));
        assert_eq!(out[1], out[2]);
    }
    #[test]
    fn delay_drains_the_tail_but_pause_clears_the_selected_source_only() {
        let mut players = Players(BTreeMap::from([(1, track(false)), (2, track(false))]));
        players.0.get_mut(&2).unwrap().clip.file.digest = "b".repeat(64);
        let mut frames = Frames::new();
        let mut audio = [0; SAMPLES];
        players.sample_bus(0, &mut frames, &mut audio, None, 50);
        assert!(audio.iter().all(|&v| v == 0));
        players.control(1, Transport::Pause);
        players.sample_bus(1920, &mut frames, &mut audio, None, 50);
        assert!(audio[..480].iter().all(|&v| v == 0));
        assert!(audio[480..].iter().all(|&v| v == 10));
        audio.fill(0);
        players.sample_bus(3840, &mut frames, &mut audio, None, 50);
        assert!(audio[..480].iter().all(|&v| v == 10));
        assert!(audio[480..1060].iter().all(|&v| v == 20));
        assert!(audio[1060..].iter().all(|&v| v == 0));
    }

    #[test]
    fn a_new_take_of_an_exhausted_file_starts_on_its_first_block() {
        let mut previous = Players(BTreeMap::from([(1, track(false))]));
        let mut next = Players(BTreeMap::from([(2, track(false))]));
        let mut frames = Frames::new();
        for at in [0, 1920] {
            previous.sample(at, &mut frames, &mut [0; SAMPLES]);
        }
        assert_eq!(previous.statuses()[0].position, 1920);
        assert!(!previous.statuses()[0].finished);
        next.continue_from(&mut previous);
        let mut audio = [0; SAMPLES];
        next.sample(3840, &mut frames, &mut audio);
        assert_eq!(audio, [10; SAMPLES]);
        assert_eq!(next.statuses()[0].position, 0);
        assert!(!next.statuses()[0].finished);
    }
    #[test]
    fn separate_fades_follow_one_decoder_and_keep_pending_samples_across_a_take() {
        use orange_program::scene::media::Fade;
        let mut outgoing = Players(BTreeMap::from([(1, track(true))]));
        let mut incoming = Players(BTreeMap::from([(7, track(true))]));
        let mut left = Frames::new();
        let mut right = Frames::new();
        outgoing.sample_outputs(0, &mut left, &mut [[0; SAMPLES]; 3], None, 10);
        let clip = &mut incoming.0.get_mut(&7).unwrap().clip;
        clip.fades.audio = Fade {
            in_ms: 10,
            out_ms: 10,
        };
        clip.fades.video = Fade {
            in_ms: 0,
            out_ms: 20,
        };
        clip.sends.monitor = false;
        incoming.continue_from(&mut outgoing);
        let mut old = [[0; SAMPLES]; 3];
        let mut new = [[0; SAMPLES]; 3];
        incoming.sample_outputs(1920, &mut right, &mut new, None, 10);
        outgoing.sample_outputs(1920, &mut left, &mut old, Some(&incoming), 10);
        assert!(Arc::ptr_eq(&left[&1], &right[&7]));
        assert_eq!(outgoing.presentation(1), (Some(1920), 10_000));
        assert_eq!(incoming.presentation(7), (Some(1920), 6031));
        assert_eq!(new[0], new[1]);
        assert_eq!(new[2], [0; SAMPLES]);
        assert_eq!(&new[0][..480], &[10; 480]);
        assert_eq!(&old[0][..480], &[10; 480]);
        assert!(old[0][480..].iter().all(|n| *n == 20));
        // After 480 delayed samples, the first loop has 580 samples left.
        assert_eq!(new[0][480], 20);
        assert_eq!(new[0][819], 10);
        assert_eq!(&new[0][1059..1061], &[0, 0]);
        assert_eq!(new[0][1300], 10);
        assert_eq!(new[0][1540], 20);
    }

    #[test]
    fn paused_picture_keeps_its_fade_and_an_invisible_end_does_not_flash_back() {
        let mut player = track(false);
        player.clip.hide_at_end = false;
        player.clip.fades.video.in_ms = 10;
        player.clip.fades.video.out_ms = 20;
        player.clip.fades.audio.out_ms = 20;
        let mut players = Players(BTreeMap::from([(1, player)]));
        let mut frames = Frames::new();
        players.sample(0, &mut frames, &mut [0; SAMPLES]);
        assert_eq!(players.presentation(1), (Some(0), 0));
        let mut pcm = [0; SAMPLES];
        players.sample(1920, &mut frames, &mut pcm);
        assert_eq!(players.presentation(1), (Some(1920), 6031));
        assert_eq!(pcm[0], 12);
        assert!(pcm[579..].iter().all(|v| *v == 0));
        players.control(1, Transport::Pause);
        let mut silent = [0; SAMPLES];
        players.sample(3840, &mut frames, &mut silent);
        assert_eq!(players.presentation(1), (Some(1920), 6031));
        assert_eq!(silent, [0; SAMPLES]);
        players.control(1, Transport::Play);
        players.sample(5760, &mut frames, &mut silent);
        assert!(frames.contains_key(&1));
        assert_eq!(players.presentation(1), (None, 0));
    }

    #[test]
    fn shared_file_across_transition_advances_once_and_retains_distinct_faders() {
        let mut a = Players(BTreeMap::from([(1, track(true))]));
        let mut b = Players(BTreeMap::from([(7, track(true))]));
        let mut left = Frames::new();
        let mut right = Frames::new();
        a.sample(0, &mut left, &mut [0; SAMPLES]);
        b.0.get_mut(&7).unwrap().clip.audio.percent = 50;
        b.continue_from(&mut a);
        let mut x = [0; SAMPLES];
        let mut y = [0; SAMPLES];
        b.sample(1920, &mut right, &mut y);
        a.sample_with(1920, &mut left, &mut x, Some(&b));
        assert_eq!(x, [20; SAMPLES]);
        assert_eq!(y, [10; SAMPLES]);
        assert!(Arc::ptr_eq(&left[&1], &right[&7]));
        assert_eq!(a.displayed_sample(1), Some(1920));
        assert_eq!(a.displayed_sample(1), b.displayed_sample(7));
        drop(a);
        y.fill(0);
        b.sample(3840, &mut right, &mut y);
        assert_eq!(y, [15; SAMPLES]);
        assert_eq!(b.displayed_sample(7), Some(1340));
    }

    #[test]
    fn duplicate_sources_mix_once_and_non_looping_tail_is_silent() {
        let mut players = Players(BTreeMap::from([(1, track(false)), (2, track(false))]));
        players.prepare(Duration::from_secs(1)).unwrap();
        let mut frames = Frames::new();
        let mut pcm = [0; SAMPLES];
        players.sample(0, &mut frames, &mut pcm);
        assert_eq!(pcm, [10; SAMPLES]);
        assert_eq!(frames.len(), 2);
        pcm.fill(0);
        players.sample(1920, &mut frames, &mut pcm);
        assert!(pcm[..580].iter().all(|&n| n == 20));
        assert!(pcm[580..].iter().all(|&n| n == 0));
        pcm.fill(0);
        players.sample(3840, &mut frames, &mut pcm);
        assert!(frames.is_empty() && players.statuses().iter().all(|p| p.finished));
    }
    #[test]
    fn catch_up_keeps_the_last_partial_block_visible_and_audible_once() {
        let mut players = Players(BTreeMap::from([(1, track(false))]));
        let mut frames = Frames::new();
        let mut pcm = [0; SAMPLES];
        players.sample(0, &mut frames, &mut pcm);
        pcm.fill(0);
        players.sample(3 * SAMPLES as u64, &mut frames, &mut pcm);
        assert!(frames.contains_key(&1));
        let state = players.statuses().remove(0);
        assert!(!state.finished);
        assert_eq!(state.position, 1920);
        assert_eq!(pcm[..580], [20; 580]);
        assert_eq!(pcm[580..], [0; SAMPLES - 580]);
        pcm.fill(0);
        players.sample(4 * SAMPLES as u64, &mut frames, &mut pcm);
        assert!(frames.is_empty() && players.statuses()[0].finished);
        assert_eq!(pcm, [0; SAMPLES]);
    }
    #[test]
    fn holding_the_final_video_frame_does_not_leave_its_subtitle_on_air() {
        let mut video = track(false);
        video.clip.hide_at_end = false;
        let mut players = Players(BTreeMap::from([(1, video)]));
        let mut frames = Frames::new();
        for tick in 0..3 {
            players.sample(tick * 1920, &mut frames, &mut [0; SAMPLES])
        }
        assert!(frames.contains_key(&1));
        assert_eq!(players.displayed_sample(1), None);
    }
    #[test]
    fn pausing_while_waiting_for_the_next_block_holds_a_ready_edit_point() {
        let mut players = Players(BTreeMap::from([(1, track(false))]));
        let mut frames = Frames::new();
        let mut pcm = [0; SAMPLES];
        players.sample(0, &mut frames, &mut pcm);
        let clip = players.0[&1].clip.clone();
        let (tx, rx) = mpsc::sync_channel(2);
        let p = players.0.get_mut(&1).unwrap();
        let next = p.rx.recv().unwrap();
        p.rx = rx;
        // A late decoder leaves a real current block while waiting for
        // the following one. Pausing must keep that exact block available.
        players.sample(1920, &mut frames, &mut pcm);
        assert!(players.status_for(1, &clip).unwrap().buffering);
        let picture = frames[&1].clone();
        players.control(1, Transport::Pause);
        pcm.fill(0);
        players.sample(3840, &mut frames, &mut pcm);
        let held = players.status_for(1, &clip).unwrap();
        assert!(held.paused && !held.buffering && !held.finished);
        assert_eq!(held.source_position(), 0);
        assert_eq!(players.displayed_sample(1), Some(0));
        assert_eq!(pcm, [0; SAMPLES]);
        tx.send(next).unwrap();
        players.sample(5760, &mut frames, &mut pcm);
        assert!(Arc::ptr_eq(&picture, &frames[&1]));
        players.control(1, Transport::Play);
        players.sample(7680, &mut frames, &mut pcm);
        assert_eq!(players.displayed_sample(1), Some(1920));
        assert_eq!(pcm[0], 20);

        // A pending seek has no decoded block yet and must keep its gate.
        players.seek_preview(1, &clip, 500).unwrap();
        players.control(1, Transport::Pause);
        players.sample(9600, &mut frames, &mut pcm);
        assert!(players.status_for(1, &clip).unwrap().buffering);
        assert!(!players.ready() && players.displayed_sample(1).is_none());
    }

    #[test]
    fn pause_holds_the_image_and_restart_fences_old_decode_work() {
        let mut players = Players(BTreeMap::from([(1, track(true))]));
        let mut frames = Frames::new();
        let mut pcm = [0; SAMPLES];
        players.sample(0, &mut frames, &mut pcm);
        let original = frames[&1].clone();
        players.control(1, Transport::Pause);
        pcm.fill(0);
        players.sample(1920, &mut frames, &mut pcm);
        assert!(Arc::ptr_eq(&frames[&1], &original));
        assert_eq!(players.displayed_sample(1), Some(0));
        assert_eq!(pcm, [0; SAMPLES]);
        players.control(1, Transport::Restart);
        players.sample(3840, &mut frames, &mut pcm);
        assert_eq!(pcm, [44; SAMPLES]);
        assert_eq!(players.displayed_sample(1), Some(0));
    }
    #[test]
    fn different_excerpts_have_distinct_decoders_and_mixer_identities() {
        let mut a = Players(BTreeMap::from([(1, track(true))]));
        let mut b = Players(BTreeMap::from([(2, track(true))]));
        b.0.get_mut(&2).unwrap().clip.trim.start_ms = 100;
        a.sample(0, &mut Frames::new(), &mut [0; SAMPLES]);
        b.continue_from(&mut a);
        assert!(a.0[&1].follow.is_none());
        assert!(b.0[&2].last_tick.is_none());
        a.0.insert(2, b.0.remove(&2).unwrap());
        let mut pcm = [0; SAMPLES];
        a.sample(1920, &mut Frames::new(), &mut pcm);
        assert_eq!(pcm, [30; SAMPLES]);
        assert_eq!(a.displayed_sample(1), Some(1920));
        assert_eq!(a.displayed_sample(2), Some(4800));
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn trimmed_wav_seams_preserve_only_selected_samples_at_both_rates() {
        use orange_program::{
            scene::{Input, media::Trim},
            video::Rate,
        };
        let tmp = tempfile::tempdir().unwrap();
        let store = ImageStore::new(tmp.path());
        let file = tmp.path().join("range.wav");
        let mut wav = b"RIFF".to_vec();
        let size = 96000u32;
        wav.extend_from_slice(&(size + 36).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend_from_slice(&48000u32.to_le_bytes());
        wav.extend_from_slice(&size.to_le_bytes());
        wav.extend_from_slice(b"\x02\0\x10\0data");
        wav.extend_from_slice(&size.to_le_bytes());
        let first = 389 * 48;
        let duration = 267 * 48;
        let signal = |n: usize| 1000 + (n % 317) as i16;
        for i in 0..48000 {
            let value = if (first..first + duration).contains(&i) {
                signal(i - first)
            } else {
                -18000
            };
            wav.extend_from_slice(&value.to_le_bytes());
        }
        std::fs::write(&file, wav).unwrap();
        let mut clip = Clip::new(store.import_clip(&file).unwrap());
        clip.trim = Trim {
            start_ms: 389,
            end_ms: Some(656),
        };
        for rate in [Rate::Fps25, Rate::Fps30] {
            let profile = orange_program::video::Profile {
                rate,
                ..Default::default()
            };
            for (repeat, seek_ms) in [
                (true, None),
                (false, None),
                (true, Some(655)),
                (false, Some(477)),
            ] {
                let mut scene = Scene::new(1, "trim".into());
                clip.repeat = repeat;
                scene.add(Input::Media { clip: clip.clone() }).unwrap();
                let mut players = Players::default();
                players.sync_profile(&store, &scene, &profile).unwrap();
                players.prepare(Duration::from_secs(6)).unwrap();
                let step = rate.samples();
                let mut frames = Frames::new();
                let mut n = 0;
                if let Some(ms) = seek_ms {
                    assert!(players.seek_preview(1, &clip, 388 * 48).is_err());
                    assert!(players.seek_preview(1, &clip, 656 * 48).is_err());
                    // Submit more seeks than the bounded channel can hold.
                    for jump in 0..160 {
                        players.seek_preview(1, &clip, (390 + jump) * 48).unwrap();
                    }
                    players.seek_preview(1, &clip, ms * 48).unwrap();
                    players.prepare(Duration::from_secs(6)).unwrap();
                    let status = players.statuses().remove(0);
                    assert_eq!(status.source_position(), ms * 48);
                    assert!(status.paused && !status.buffering && status.loops == 0);
                    let mut held = [0; SAMPLES];
                    for clock in [0, step as u64 * 5] {
                        match rate {
                            Rate::Fps25 => players.sample(clock, &mut frames, &mut held),
                            Rate::Fps30 => {
                                let mut bus = [[0i32; 1600]; 1];
                                players.sample_outputs(clock, &mut frames, &mut bus, None, 0);
                                assert_eq!(bus[0], [0; 1600]);
                            }
                        }
                        assert_eq!(held, [0; SAMPLES]);
                        assert_eq!(players.statuses()[0].source_position(), ms * 48);
                    }
                    players.control(1, Transport::Play);
                    n = ms as usize * 48 - first;
                }
                for tick in 0..28 {
                    let mut bus = [[0i32; SAMPLES]; 1];
                    let deadline = Instant::now() + Duration::from_secs(4);
                    loop {
                        bus[0].fill(0);
                        let clock = tick * step as u64;
                        match rate {
                            Rate::Fps25 => {
                                players.sample_outputs(clock, &mut frames, &mut bus, None, 0)
                            }
                            Rate::Fps30 => {
                                let mut tmp = [[0i32; 1600]; 1];
                                players.sample_outputs(clock, &mut frames, &mut tmp, None, 0);
                                bus[0][..1600].copy_from_slice(&tmp[0]);
                            }
                        }
                        if !players.statuses()[0].buffering {
                            break;
                        }
                        assert!(Instant::now() < deadline, "decoder timeout");
                        std::thread::sleep(Duration::from_millis(4));
                    }
                    let p = players.statuses().remove(0);
                    assert_eq!(p.duration, duration as u64);
                    assert_eq!(p.file_duration, 48000);
                    assert_eq!(p.source_position(), first as u64 + p.position);
                    for &got in &bus[0][..step] {
                        let expected = if repeat || n < duration {
                            i32::from(signal(n % duration))
                        } else {
                            0
                        };
                        assert_eq!(got, expected, "{rate:?} repeat={repeat}, sample {n}");
                        n += 1;
                    }
                }
            }
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn wav_loop_at_fractional_video_frame_never_pads_audio() {
        use orange_program::scene::Input;
        let dir = tempfile::tempdir().unwrap();
        let store = ImageStore::new(dir.path());
        let file = dir.path().join("loop.wav");
        let count = 12960u32;
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&(count * 2 + 36).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend_from_slice(&48000u32.to_le_bytes());
        wav.extend_from_slice(&96000u32.to_le_bytes());
        wav.extend_from_slice(b"\x02\0\x10\0data");
        wav.extend_from_slice(&(count * 2).to_le_bytes());
        for _ in 0..count {
            wav.extend_from_slice(&1000i16.to_le_bytes());
        }
        std::fs::write(&file, wav).unwrap();
        let mut clip = Clip::new(store.import_clip(&file).unwrap());
        clip.repeat = true;
        let mut scene = Scene::new(1, "loop".into());
        scene.add(Input::Media { clip }).unwrap();
        let mut players = Players::default();
        players.sync(&store, &scene).unwrap();
        players.prepare(Duration::from_secs(5)).unwrap();
        let mut frames = Frames::new();
        for tick in 0..19 {
            let mut pcm = [0; SAMPLES];
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                players.sample(tick * 1920, &mut frames, &mut pcm);
                if !players.statuses()[0].buffering {
                    break;
                }
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(4));
            }
            assert!(pcm.iter().all(|&s| s == 1000), "silent seam at {tick}");
        }
        assert_eq!(players.statuses()[0].loops, 2);
    }
}

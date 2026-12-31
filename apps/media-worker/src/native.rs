pub(crate) mod backup;
mod clean;
#[cfg(windows)]
pub(crate) mod hardware;
pub(crate) mod isolated;
mod parallel;
pub(crate) mod picture;
use crate::config::NativeSource;
use crate::encode::{AudioOutputs, AudioPackets, FRAME_SAMPLES, RATE, VideoEncoder};
use crate::ingest::Room;
use crate::live_voice::Track;
use crate::rtmp::{Feed, Message};
use crate::scenes::{OnAir, Prepared};
use crate::{monitor, output};
use orange_avatar::{FrameRequest, Session};
use orange_program::canvas::Canvas;
use orange_program::signal::frame_sample;
use serde_json::json;
use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
enum Encoder {
    Direct(VideoEncoder),
    Concurrent(Box<isolated::Lane>),
    #[cfg(windows)]
    Hardware(Box<hardware::Lane>),
}
impl Encoder {
    fn open(
        profile: &orange_program::video::Profile,
        canvas: Canvas,
        concurrent: Option<isolated::Role>,
    ) -> Result<(Self, Message)> {
        #[cfg(windows)]
        if VideoEncoder::hardware_selected(profile)? {
            let lane = hardware::Lane::open(profile, canvas)?;
            let header = lane.header();
            return Ok((Self::Hardware(Box::new(lane)), header));
        }
        if let Some(role) = concurrent {
            let (lane, header) = isolated::Lane::open(profile, canvas, role)?;
            return Ok((Self::Concurrent(Box::new(lane)), header));
        }
        let (w, h) = profile.resolution.size(canvas);
        let enc = VideoEncoder::new(w, h, profile)?;
        let header = enc.header()?;
        Ok((Self::Direct(enc), header))
    }
}

// Count extra concurrent pictures beyond the primary programme.
fn parallel_count(variants: &[Variant]) -> usize {
    let public = variants
        .iter()
        .filter(|v| !v.failed && matches!(v.encoder, Encoder::Concurrent(_)))
        .count();
    public.saturating_sub(1) + variants.iter().filter(|v| v.private.is_some()).count()
}

fn encoder_health(variants: &[Variant]) -> Vec<serde_json::Value> {
    let mut health = Vec::new();
    for variant in variants {
        match &variant.encoder {
            #[cfg(windows)]
            Encoder::Hardware(lane) => health.push(lane.status()),
            Encoder::Concurrent(lane) => health.push(lane.status()),
            Encoder::Direct(_) => {}
        }
        if let Some(clean) = &variant.private {
            health.push(clean.status());
        }
    }
    health
}

struct Variant {
    clean_only: bool,
    private: Option<Box<clean::Lane>>,
    failed: bool,
    slate: Vec<u8>,
    covered: bool,
    refresh: bool,
    next_refresh: u64,
    monitor_clock: orange_program::video::MonitorClock,
    stream_clock: orange_program::video::MonitorClock,
    file_clock: orange_program::video::MonitorClock,
    file_tap: Option<orange_program::monitor_feed::Tap>,
    captions: Option<crate::captions::Overlay>,
    canvas: Canvas,
    encoder: Encoder,
    feed: Feed,
    rgba: Vec<u8>,
}

impl Variant {
    fn cover(&mut self, active: bool) {
        self.refresh = self.covered != active;
        if active {
            self.rgba.copy_from_slice(&self.slate);
            if self.refresh {
                self.monitor_clock.silence_pending();
                self.stream_clock.silence_pending();
                self.file_clock.silence_pending();
            }
        }
        self.covered = active;
    }
    fn prepare<const N: usize>(
        &mut self,
        room: &Room,
        tick: u64,
        sample: u64,
        mixed: &orange_program::mix::Outputs<N>,
    ) {
        use orange_program::monitor_feed::Tap;
        let video = &room.config.video;
        let canvas = self.canvas;
        let size = video.resolution.size(canvas);
        let file = if room.local_standby && !self.failed {
            room.recorder.monitor_tap(canvas)
        } else {
            None
        };
        // Each rendered buffer owns its thumbnail for exactly this tick.
        // The public taps may share a JPEG, never their PCM blocks.
        let main = monitor::Thumbnail::new(&self.rgba, size);
        let private = self
            .private
            .as_ref()
            .map(|lane| monitor::Thumbnail::new(&lane.pixels, size));
        if self.refresh || tick.is_multiple_of(u64::from(video.rate.fps() / 5)) {
            monitor::preview_pair(
                sample,
                &main,
                canvas,
                self.clean_only,
                file.zip(private.as_ref()),
            );
        }
        self.monitor_clock
            .push(sample, &mixed.monitor.pcm, |at, block| {
                room.listen.publish(canvas, Tap::Monitor, at, block, &main);
            });
        self.stream_clock
            .push(sample, &mixed.stream.pcm, |at, block| {
                room.listen.publish(canvas, Tap::Stream, at, block, &main);
            });
        // Preserve 1920-sample boundaries at 30 fps. Never include the
        // previous run's or the paused interval's partial block.
        if self.file_tap != file {
            self.file_clock.silence_pending();
            self.file_tap = file;
        }
        self.file_clock
            .push(sample, &mixed.recording.pcm, |at, block| {
                if let Some(tap) = file {
                    room.listen
                        .publish(canvas, tap, at, block, private.as_ref().unwrap_or(&main));
                }
            });
        // Coalesce joins for this canvas without restarting the encoder,
        // interrupting a healthy publisher or advancing the programme clock.
        let backup = self.feed.take_backup_keyframe();
        let key = (tick >= self.next_refresh && self.feed.take_refresh()) || backup;
        if key {
            self.next_refresh = tick + u64::from(video.rate.fps()).div_ceil(2);
        }
        if self.failed {
            return;
        }
        match &mut self.encoder {
            Encoder::Direct(enc) => {
                if key {
                    enc.request_keyframe();
                }
            }
            #[cfg(windows)]
            Encoder::Hardware(lane) => lane.begin(&self.rgba, sample, key),
            Encoder::Concurrent(lane) => {
                if backup {
                    lane.request_keyframe();
                } else if key {
                    lane.request_join();
                }
            }
        }
    }
}

fn capture_still(still: Option<crate::listen::still::Shot>, variants: &[Variant], sample: u64) {
    if let Some(shot) = still
        && let Some(v) = variants.iter().find(|v| v.canvas == shot.canvas)
        && !v.covered
        && !v.failed
        && !v.clean_only
    {
        // Always take the composited output. The separate clean lane can
        // contain pixels hidden by cards and overlays on the public canvas.
        shot.submit(sample, &v.rgba);
    }
}

const VIDEO_WAIT: Duration = Duration::from_millis(55);
struct Delivery {
    any: bool,
    all: bool,
}
fn finish_audio<const N: usize>(
    variants: &mut [Variant],
    audio: &mut AudioOutputs<N>,
    recorder: &crate::recording::Recorder,
    end: u64,
) -> Result<()> {
    // A remote publisher must stop immediately on loss of its grant.
    if end == 0 || crate::supervisor::has_lease() {
        return Ok(());
    }
    // Complete a possible last file picture before draining its AAC tail.
    let until = std::time::Instant::now() + VIDEO_WAIT;
    for variant in variants.iter_mut() {
        if let Encoder::Concurrent(lane) = &mut variant.encoder {
            lane.flush_file(until, &variant.feed, end);
        }
        if let Some(private) = &mut variant.private {
            private.flush_file(until, end);
        }
    }
    let packets = audio.finish(end, recorder)?;
    for variant in variants {
        if let Some(private) = &variant.private
            && private.audio(&packets).is_err()
        {
            variant.feed.recording_video_failed();
        }
        if variant.failed
            || matches!(&variant.encoder,Encoder::Concurrent(lane) if lane.recovering())
        {
            continue;
        }
        variant
            .feed
            .audio(&packets.stream, packets.recording.as_deref())?;
    }
    Ok(())
}

fn publish(
    variants: &mut [Variant],
    sound: &AudioPackets,
    at: u64,
    recording: &[i16],
) -> Result<Delivery> {
    // A single deadline for all video work on this tick, including the
    // private recording. Outstanding requests are only polled on later ticks.
    let until = std::time::Instant::now() + VIDEO_WAIT;
    let mut sent = 0;
    let mut disabled = 0;
    let multiple = variants.len() > 1;
    // The picture and monitor checks have released this tick's buffers.
    for v in variants.iter_mut().filter(|v| !v.failed) {
        if let Some(private) = &mut v.private {
            private.begin(at, v.refresh);
        }
        if let Encoder::Concurrent(lane) = &mut v.encoder {
            lane.begin(at, &mut v.rgba, &v.feed, v.refresh);
        }
    }
    // Return network packets before giving a recording-only picture
    // any remaining time. Both passes use the exact same deadline.
    for file in [false, true] {
        for v in variants
            .iter_mut()
            .filter(|v| matches!(&v.encoder,Encoder::Concurrent(lane) if lane.file_only()) == file)
        {
            if v.failed {
                disabled += 1;
                continue;
            }

            let result = (|| -> Result<bool> {
                match &mut v.encoder {
                    Encoder::Direct(enc) => {
                        for packet in enc.frame(&v.rgba)? {
                            v.feed.native_picture(packet, at, recording)?;
                        }
                    }
                    Encoder::Concurrent(lane) => {
                        if !lane.finish(until, &v.feed, at, &mut v.rgba, recording, sound)? {
                            return Ok(false);
                        }
                    }
                    #[cfg(windows)]
                    Encoder::Hardware(lane) => {
                        if !lane.finish(until, &v.feed, at, recording)? {
                            return Ok(false);
                        }
                    }
                }
                v.feed.audio(&sound.stream, sound.recording.as_deref())?;
                Ok(true)
            })();
            match result {
                Ok(true) => sent += 1,
                Ok(false) => (),
                Err(_) if v.clean_only && multiple => {
                    v.feed.recording_video_failed();
                    v.failed = true;
                    disabled += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }
    // Deliver public output first. Private transport errors stay confined
    // to the recorder and never route the public overlay to a clean file.
    for v in &mut *variants {
        if let Some(private) = &mut v.private
            && private.publish(sound, at, recording, until).is_err()
        {
            v.feed.recording_video_failed();
            v.private = None;
        }
    }
    Ok(Delivery {
        any: sent > 0,
        all: sent + disabled == variants.len(),
    })
}

struct Renderer {
    gestures: orange_avatar::Gestures,
    _child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}
impl Renderer {
    async fn open(source: &NativeSource, views: &[[u32; 2]]) -> Result<Self> {
        let exe = std::env::current_exe()?.with_file_name(format!(
            "orange-avatar-worker{}",
            std::env::consts::EXE_SUFFIX
        ));
        let mut command = Command::new(exe);
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        let mut child = command
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = child.stdin.take().ok_or("missing renderer input")?;
        let mut output = BufReader::new(child.stdout.take().ok_or("missing renderer output")?);
        let session = Session {
            asset: source.asset.clone(),
            width: views[0][0],
            height: views[0][1],
            additional: views[1..].to_vec(),
        };
        let mut init = serde_json::to_vec(&session)?;
        init.push(b'\n');
        input.write_all(&init).await?;
        let mut header = Vec::new();
        (&mut output)
            .take(8192)
            .read_until(b'\n', &mut header)
            .await?;
        let reply: serde_json::Value = serde_json::from_slice(&header)?;
        if reply["format"] != "RGBA8"
            || reply["version"] != if views.len() == 1 { 1 } else { 2 }
            || reply["canvases"] != json!(views)
        {
            return Err("角色渲染器未就绪".into());
        }
        Ok(Self {
            gestures: serde_json::from_value(reply["gestures"].clone()).unwrap_or_default(),
            _child: child,
            input,
            output,
        })
    }
    async fn frame(&mut self, pose: FrameRequest, variants: &mut [Variant]) -> Result<()> {
        let mut msg = serde_json::to_vec(&pose)?;
        msg.push(b'\n');
        self.input.write_all(&msg).await?;
        if self.output.read_u64_le().await? != pose.sample_48k {
            return Err("角色帧时标不符".into());
        }
        for v in variants {
            self.output.read_exact(&mut v.rgba).await?;
        }
        Ok(())
    }
}

pub async fn run(room: Arc<Room>, stop: watch::Receiver<bool>) -> bool {
    let mut feeds = BTreeMap::new();
    let mut outputs = output::Group::new();
    for (d, enabled) in room.config.destinations.iter().zip(&room.switches) {
        let canvas = d.canvas.unwrap_or_default();
        let feed = feeds
            .entry(canvas)
            .or_insert_with(|| Feed::new(room.recorder.clone(), Some(canvas)));
        monitor::report(json!({"destination":d.id,"canvas":canvas}));
        outputs.publish(d.clone(), feed.clone(), enabled.subscribe());
    }
    if let Some(canvas) = room.config.recording.as_ref().and_then(|r| r.canvas) {
        feeds
            .entry(canvas)
            .or_insert_with(|| Feed::new(room.recorder.clone(), Some(canvas)));
    }
    let control = room.clone();
    let result = tokio::task::spawn_blocking(move || -> Result<()> {
        let rt = programme_runtime()?;
        match room.config.video.rate {
            orange_program::video::Rate::Fps25 => rt.block_on(produce::<1920>(room, feeds, stop)),
            orange_program::video::Rate::Fps30 => rt.block_on(produce::<1600>(room, feeds, stop)),
        }
    })
    .await;
    control
        .gestures
        .close(control.config.video.rate.samples() as u64);
    control.recorder.stop();
    let clean = matches!(result, Ok(Ok(())));
    outputs.finish(clean).await;
    match result {
        Ok(Ok(())) => monitor::report(json!({"source":"idle"})),
        Ok(Err(e)) => monitor::report(json!({"source":"failed","source_error":e.to_string()})),
        Err(_) => monitor::report(json!({"source":"failed","source_error":"节目编码进程意外退出"})),
    }
    clean
}

struct HostBlock<const N: usize> {
    reserved: bool,
    pcm: [i16; N],
    mouth: u8,
    scripted: Option<crate::playout::Block<N>>,
}
impl<const N: usize> HostBlock<N> {
    fn silent() -> Self {
        Self {
            reserved: true,
            pcm: [0; N],
            mouth: 0,
            scripted: None,
        }
    }
}
fn host_audio<const N: usize>(
    room: &Room,
    track: &mut Track,
    opening: &mut Option<String>,
    sample: u64,
    ready: bool,
    captions: bool,
    delay_ms: u16,
) -> Result<(u64, HostBlock<N>)> {
    let Some(voice) = &room.voice else {
        return Ok((0, HostBlock::silent()));
    };
    let on_air = monitor::has_sending_target() || room.recorder.writing();
    let (revision, block) = room.handoff.frame(|human| -> Result<HostBlock<N>> {
        if ready
            && !human
            && on_air
            && let Some(text) = opening.take()
        {
            voice.submit("opening".into(), crate::live_voice::Prompt::Say(text), true)?;
        }
        // The first block after cancellation also acknowledges the old
        // generation's silence and drops buffered PCM and its caption.
        let (pcm, mouth, manual) = track.block(voice, sample, captions, delay_ms);
        if human || !ready {
            return Ok(HostBlock::silent());
        }
        let scripted = room
            .script
            .as_ref()
            .and_then(|p| p.block(manual, on_air, sample, captions, delay_ms));
        let (mut pcm, mouth) = scripted.as_ref().map_or((pcm, mouth), |b| (b.pcm, b.mouth));
        // Never ramp a new script over a cancelled answer or carry sound
        // through a human takeover, missing renderer or standby frame.
        if scripted.is_none() {
            track.release(&mut pcm);
        }
        Ok(HostBlock {
            reserved: manual.is_some() || scripted.is_some() || pcm.iter().any(|v| *v != 0),
            pcm,
            mouth,
            scripted,
        })
    });
    Ok((revision, block?))
}

async fn produce<const N: usize>(
    room: Arc<Room>,
    feeds: BTreeMap<Canvas, Feed>,
    mut stop: watch::Receiver<bool>,
) -> Result<()> {
    let initial = if let Some(pattern) = room.config.test_pattern {
        let mut scene = orange_program::scene::Scene::new(1, "测试信号".into());
        scene.add(orange_program::scene::Input::Pattern)?;
        scene.tone = pattern.tone;
        Some(scene)
    } else {
        room.config.scene.clone()
    };
    let prepared = initial
        .map(|s| Prepared::with_profile(s, room.scenes.as_ref(), &room.config.video))
        .transpose()?;
    if feeds.is_empty() {
        return preview_scene(&room, prepared.ok_or("missing preview source")?, stop).await;
    }
    let mut audio = AudioOutputs::<N>::new(room.config.destinations.is_empty())?;
    let mut variants = Vec::new();
    let mut views = Vec::new();
    let captions = room
        .config
        .host()
        .filter(|s| s.rundown.show_captions)
        .map(|s| s.rundown.caption_layout);
    let mut extra = room.config.clean_encoder();
    let concurrent = feeds.len() > 1 || extra.is_some();
    for (canvas, mut feed) in feeds {
        let (w, h) = room.config.video.resolution.size(canvas);
        let role = if room
            .config
            .destinations
            .iter()
            .any(|d| d.canvas.unwrap_or_default() == canvas)
        {
            isolated::Role::Programme
        } else {
            isolated::Role::Recording
        };
        let (encoder, header) =
            Encoder::open(&room.config.video, canvas, concurrent.then_some(role))?;
        let private = if extra.as_ref().is_some_and(|(c, _)| *c == canvas) {
            let (_, profile) = extra.take().unwrap();
            feed.publish_only();
            Some(clean::Lane::new(
                &profile,
                canvas,
                room.recorder.clone(),
                audio.header()?,
            )?)
        } else {
            None
        };
        feed.send(header)?;
        feed.send(audio.header()?)?;
        let mut metadata = rml_rtmp::sessions::StreamMetadata::new();
        metadata.video_width = Some(w);
        metadata.video_height = Some(h);
        metadata.video_frame_rate = Some(room.config.video.rate.fps() as f32);
        metadata.video_bitrate_kbps = Some(room.config.video.bitrate_kbps);
        metadata.audio_bitrate_kbps = Some(orange_program::video::AAC_KBPS);
        metadata.audio_sample_rate = Some(RATE as u32);
        metadata.audio_channels = Some(1);
        metadata.audio_codec_id = Some(10);
        metadata.video_codec_id = Some(7);
        feed.send(Message::Metadata(metadata))?;
        views.push([w, h]);
        variants.push(Variant {
            clean_only: room.config.clean_canvas() == Some(canvas) && private.is_none(),
            private,
            failed: false,
            slate: room
                .config
                .standby
                .render(canvas, room.config.video.resolution)?
                .0,
            covered: false,
            refresh: false,
            next_refresh: 0,
            monitor_clock: Default::default(),
            stream_clock: Default::default(),
            file_clock: Default::default(),
            file_tap: None,
            captions: captions
                .map(|layout| {
                    crate::captions::Overlay::new(
                        canvas,
                        room.config.video.resolution,
                        layout.style(canvas),
                    )
                })
                .transpose()?,
            canvas,
            encoder,
            feed,
            rgba: vec![0; (w * h * 4) as usize],
        });
    }
    monitor::report(json!({"video_profile":room.config.video}));
    if let Some(scene) = prepared {
        return broadcast_scene(&room, scene, variants, audio, stop).await;
    }
    let mut emergency = backup::Backup::open(&room)?;
    let source = room.config.native.as_ref().ok_or("missing native source")?;
    let mut renderer =
        Some(timeout(Duration::from_secs(10), Renderer::open(source, &views)).await??);
    let voice = room
        .voice
        .as_ref()
        .ok_or("native speech controller unavailable")?;
    let mut opening = (room.script.is_none() && !source.opening.trim().is_empty())
        .then(|| source.opening.clone());
    let mut track = Track::default();
    let mut inputs = room.mixer.open(room.config.mix.as_ref());
    let mut tick = 0u64;
    let mut deadline = Instant::now();
    let mut retry = deadline;
    let mut restarting = JoinSet::new();
    let mut measured_since = deadline;
    let mut measured_frames = 0u32;
    let mut timing = orange_program::video::Timings::default();
    monitor::report(json!({"source":"publishing"}));
    loop {
        if *stop.borrow() {
            break;
        }
        tokio::select! {
            _=stop.changed()=>break,
            _=tokio::time::sleep_until(deadline)=>()
        }
        let frame_start = Instant::now();
        let still = room.listen.still.begin_frame();
        let standby = room.standby.frame();
        if standby.active {
            opening = None;
        }
        let (
            revision,
            HostBlock {
                pcm,
                mouth,
                scripted,
                ..
            },
        ) = host_audio::<N>(
            &room,
            &mut track,
            &mut opening,
            tick * N as u64,
            renderer.is_some() && !standby.active,
            captions.is_some(),
            inputs.begin().effects.presenter_ms,
        )?;
        let pose = FrameRequest {
            sample_48k: tick * N as u64,
            mouth,
            blink: (tick * N as u64) % 172800 < 5760,
            greeting: false,
            greeting_ms: 0,
            greeting_strength: None,
        };
        if let Some(result) = restarting.try_join_next() {
            renderer = result.ok().flatten();
            retry = Instant::now() + Duration::from_secs(2);
        }
        if renderer.is_none() && restarting.is_empty() && Instant::now() >= retry {
            let source = source.clone();
            let views = views.clone();
            restarting.spawn(async move {
                timeout(Duration::from_secs(10), Renderer::open(&source, &views))
                    .await
                    .ok()
                    .and_then(std::result::Result::ok)
            });
        }
        let paint_start = Instant::now();
        let presenter = renderer
            .as_ref()
            .and_then(|r| Some((r._child.id()?, r.gestures)));
        let pose = room
            .gestures
            .picture(
                &room,
                standby,
                revision,
                presenter,
                pose,
                crate::gestures::Cues {
                    script: scripted.as_ref().and_then(|b| b.gesture_frame),
                    reaction: None,
                },
            )
            .pose;
        if let Some(r) = &mut renderer
            && !matches!(
                timeout(Duration::from_millis(160), r.frame(pose, &mut variants)).await,
                Ok(Ok(()))
            )
        {
            renderer = None;
            voice.cancel();
            retry = Instant::now() + Duration::from_secs(2);
            monitor::report(
                json!({"programme":{"frame":tick,"rendering":false,"state":"fallback"}}),
            );
        }
        // While the actor is unavailable, keep a continuous neutral slate and silent programme.
        let covered = standby.active || renderer.is_none();
        emergency.advance::<N>(&room, standby, covered);
        if covered {
            inputs.silence();
            if !variants[0].covered {
                audio.silence_pending();
                room.recorder.silence_pending();
            }
        }
        let silence = [0; N];
        let role_pcm = if renderer.is_some() { &pcm } else { &silence };
        if !covered {
            inputs.input_release_gate(&room.standby, standby);
        }
        let mixed = inputs.mix(pose.sample_48k, role_pcm);
        let sending = monitor::has_sending_target();
        let writing = room.recorder.writing_epoch();
        inputs.observe_sound(pose.sample_48k, &mixed, sending, writing);
        let audible = mixed.role_audible(sending, writing.is_some());
        let sound = audio.frame(pose.sample_48k, &mixed, &room.recorder)?;
        let caption = scripted
            .as_ref()
            .and_then(|b| b.caption.as_ref())
            .or(track.caption.as_ref());
        let layout = room
            .live_captions
            .as_ref()
            .map(|c| c.frame(pose.sample_48k));
        for v in &mut variants {
            if renderer.is_some()
                && let (Some(cue), Some(overlay)) = (caption, &mut v.captions)
            {
                if let Some(layout) = layout {
                    overlay.configure(layout.view(v.canvas))?;
                }
                overlay.paint(cue, &mut v.rgba, None);
            }
            v.cover(covered);
            emergency.paint(v);
            v.prepare(&room, tick, pose.sample_48k, &mixed);
        }
        capture_still(still, &variants, pose.sample_48k);
        if room.local_standby {
            room.picture_watch
                .observe(&room.config, &variants, pose.sample_48k);
        }
        let publish_start = Instant::now();
        let delivery = publish(&mut variants, &sound, pose.sample_48k, &mixed.recording.pcm)?;
        timing.observe(
            room.config.video.rate,
            [
                paint_start.duration_since(frame_start),
                publish_start.duration_since(paint_start),
                publish_start.elapsed(),
            ],
        );
        room.gestures.encoded(
            pose.sample_48k,
            delivery.all && !covered && pose.greeting_strength != Some(0),
        );
        track.encoded(voice, delivery.any, renderer.is_some() && audible, role_pcm);
        if renderer.is_some()
            && let (Some(player), Some(block)) = (&room.script, &scripted)
        {
            player.encoded(block);
        }
        if delivery.all {
            room.standby
                .encoded(standby, pose.sample_48k, renderer.is_none());
            room.handoff.encoded(revision, pose.sample_48k);
        }
        measured_frames += 1;
        let window = measured_since.elapsed();
        if (tick == 0 || window >= Duration::from_secs(1))
            && let Some(r) = &renderer
        {
            let fps = (window >= Duration::from_secs(1))
                .then(|| f64::from(measured_frames) / window.as_secs_f64());
            monitor::report(
                json!({"programme":{"frame":tick,"sample_48k":pose.sample_48k,"rendering":true,"mouth":mouth,"renderer_pid":r._child.id(),"actual_fps":fps,"frame_work":timing.work,"peak_frame":timing.peak,"parallel_video_encoders":parallel_count(&variants),"profile":room.config.video,"encoder_health":encoder_health(&variants),"video_encoders":variants.len(),"audio_encoders":audio.count()}}),
            );
            measured_since = Instant::now();
            measured_frames = 0;
        }
        tick += 1;
        deadline += Duration::from_secs_f64(N as f64 / RATE as f64);
        if Instant::now().saturating_duration_since(deadline) > Duration::from_millis(400) {
            deadline = Instant::now();
        }
    }
    finish_audio(&mut variants, &mut audio, &room.recorder, tick * N as u64)
}

// A preview never opens an encoder, allocates a network feed or journals a show.
async fn preview_scene(
    room: &Room,
    initial: Prepared,
    mut stop: watch::Receiver<bool>,
) -> Result<()> {
    let mut programme = OnAir::new(initial);
    let mut frame = Vec::new();
    let fps = room.config.video.rate.fps();
    let start = Instant::now();
    let mut timer = tokio::time::interval(Duration::from_millis(40));
    let mut next_picture = 0;
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    monitor::report(json!({"source":"previewing"}));
    while !*stop.borrow() {
        tokio::select! {
            _ = stop.changed() => break,
            _ = timer.tick() => {}
        }
        let tick = (start.elapsed().as_nanos() * u128::from(fps) / 1_000_000_000) as u64;
        let sample = frame_sample(tick, NonZeroU32::new(fps).unwrap()).ok_or("clock overflow")?;
        if programme.advance(
            room.scenes.as_ref(),
            sample,
            &mut [[0; FRAME_SAMPLES]; 3],
            0,
        ) {
            next_picture = tick;
        }
        programme.time_captures(sample, false, room.scenes.as_ref());
        programme.host_pose(sample, 0);
        if tick < next_picture {
            continue;
        }
        next_picture = tick + 5;
        for canvas in [Canvas::Landscape, Canvas::Portrait] {
            let (w, h) = canvas.size();
            frame.resize((w * h * 4) as usize, 0);
            programme.paint(canvas, sample, &mut frame);
            programme.paint_credit(canvas, &mut frame)?;
            monitor::preview_frame(sample, &frame, canvas, canvas.size());
        }
        if let Some(s) = &room.scenes {
            let _ = s.published(&programme.current.scene, sample);
        }
    }
    Ok(())
}

/// The probe must park on the same I/O driver as the live scene mixer.
/// A timer-only runtime uses a different wait path even for identical ticks.
pub(crate) fn programme_runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

#[test]
fn programme_runtime_drives_io_and_audio_ticks_together() {
    let rt = programme_runtime().unwrap();
    rt.block_on(async {
        // Register an ephemeral loopback socket. No data leaves this host.
        let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let mut clock = programme_clock::<1920>();
        clock.tick().await;
        socket
            .send_to(&[1], socket.local_addr().unwrap())
            .await
            .unwrap();
        let mut data = [0];
        let read = tokio::time::timeout(Duration::from_secs(2), socket.recv_from(&mut data))
            .await
            .unwrap()
            .unwrap();
        assert_eq!((read.0, data), (1, [1]));
        assert_eq!(
            clock.missed_tick_behavior(),
            tokio::time::MissedTickBehavior::Skip
        );
        assert_eq!(clock.period(), Duration::from_millis(40));
        assert_eq!(
            programme_clock::<1600>().period(),
            Duration::from_secs_f64(1.0 / 30.0)
        );
    });
}

/// Schedule the real mixer and the standalone audio check on the same
/// clock. Never run a burst of back-to-back reads to catch up a late timer.
pub(crate) fn programme_clock<const N: usize>() -> tokio::time::Interval {
    let mut clock = tokio::time::interval(Duration::from_secs_f64(N as f64 / RATE as f64));
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    clock
}

async fn broadcast_scene<const N: usize>(
    room: &Room,
    initial: Prepared,
    mut variants: Vec<Variant>,
    mut audio: AudioOutputs<N>,
    mut stop: watch::Receiver<bool>,
) -> Result<()> {
    let team_audio = room.config.team_switch.is_some()
        && (initial.scene.tone || initial.scene.clips().next().is_some());
    let mut programme = OnAir::new(initial);
    let mut emergency = backup::Backup::open(room)?;
    let mut backup = None;
    let mut backup_sample = 0;
    if let Some(settings) = &room.config.team_switch {
        backup = settings
            .backup
            .as_ref()
            .and_then(|scene| Prepared::with_profile(scene.clone(), None, &room.config.video).ok())
            .map(OnAir::new);
        room.standby
            .begin_team(settings.start_covered, backup.is_some());
    }
    let canvases: Vec<_> = variants.iter().map(|v| v.canvas).collect();
    #[cfg(target_os = "macos")]
    parallel::warm::prepare(&mut programme, &mut variants, room, &stop);
    let fps = NonZeroU32::new(room.config.video.rate.fps()).unwrap();
    let mut pcm = [[0; N]; 3];
    let mut inputs = room.mixer.open(room.config.mix.as_ref());
    let mut timer = programme_clock::<N>();
    let mut track = Track::default();
    let mut previous_pid = None;
    let mut opening = room
        .config
        .scene_host
        .as_ref()
        .filter(|h| room.script.is_none() && !h.opening.trim().is_empty())
        .map(|h| h.opening.clone());
    let captions = room
        .config
        .scene_host
        .as_ref()
        .is_some_and(|h| h.rundown.show_captions);
    monitor::report(json!({"source":"publishing"}));
    let mut tick = 0;
    let mut measured_since = Instant::now();
    let mut measured_frames = 0;
    let mut timing = orange_program::video::Timings::default();
    while !*stop.borrow() {
        tokio::select! {
            _ = stop.changed() => break,
            _ = timer.tick() => {}
        }
        let frame_start = Instant::now();
        let still = room.listen.still.begin_frame();
        let sample = frame_sample(tick, fps).ok_or("clock overflow")?;
        let prior = room.standby.frame();
        let mut levels = inputs.begin();
        let media_delay = |levels: orange_program::mix::Levels| {
            if !prior.active && levels.programme_audible() {
                levels.effects.media_ms
            } else {
                0
            }
        };
        if room.local_standby
            && let Some(s) = &room.scenes
        {
            let stopping = {
                let permit = room.standby.permit().ok();
                let gate = permit.as_ref().map(|p| p.revision());
                s.advance_checked(sample, gate, media_delay(levels), |edit| {
                    gate.is_some_and(|g| room.mixer.check_take(edit, g).is_ok())
                })
            };
            if stopping {
                // Do not generate an extra video frame or read new inputs.
                // Drain only pending AAC for the programme already produced.
                let result = finish_audio(&mut variants, &mut audio, &room.recorder, sample);
                s.playlist_stop.publish(result.is_ok());
                let _ = stop.wait_for(|value| *value).await;
                return result;
            }
        }
        let changed = programme.sample_inputs(room.scenes.as_ref(), sample, |s| {
            // Keep the same lock order as control requests. Drop the permit
            // before sampling the new visit and checking capture loss.
            let permit = room.standby.permit().ok();
            s.begin_frame_with(sample, |edit| {
                let Some(gate) = permit.as_ref() else {
                    return false;
                };
                let Ok(recalled) = inputs.recall_for_take(edit, gate.revision(), sample) else {
                    return false;
                };
                levels = recalled;
                true
            })
        });
        let delay = media_delay(levels);
        let (standby, rejected) = room.standby.prepare_frame(
            prior,
            programme.capture_loss(&canvases),
            || room.suspend_host(),
            |request| {
                team_audio
                    && !*stop.borrow()
                    && room
                        .scenes
                        .as_ref()
                        .is_some_and(|s| room.config.scene_host.is_none() || s.host_ready())
                    && room.mixer.start_team_return(request, sample)
            },
        );
        if let Some(id) = rejected {
            monitor::report(json!({"operator_ack":{"id":id,"accepted":false}}));
        }
        // An automatic cut or a capture loss on this very frame wins
        // over any edit admitted on the outgoing, uncovered visit.
        if room.local_standby
            && let Some(s) = &room.scenes
        {
            let gate = (!standby.active).then(|| standby.revision());
            s.advance_media_cue(&mut programme.current, sample, gate);
            s.commit_layers(&mut programme.current, sample, gate);
            s.commit_text(&mut programme.current, sample, gate);
            s.commit_slides(&mut programme.current, sample, gate);
        }
        programme.sample_media(room.scenes.as_ref(), sample, &mut pcm, delay);
        // One gain per bus after media timing and scene crossfade. Microphone,
        // desktop and speech signals join later in the normal router.
        if (room.local_standby || team_audio) && room.scenes.is_some() {
            let gate = (!standby.active).then(|| standby.revision());
            let cue = if changed && gate.is_some() {
                room.scenes.as_ref().and_then(|s| s.playlist_fade(sample))
            } else {
                None
            };
            room.mixer.fade_media(sample, gate, &mut pcm, cue);
        }
        if standby.active {
            opening = None;
            inputs.silence();
            if !variants[0].covered {
                audio.silence_pending();
                room.recorder.silence_pending();
            }
        }
        if standby.active
            && let Some(standin) = &mut backup
        {
            standin.advance(None, backup_sample, &mut [[0; N]; 3], 0);
        }
        emergency.advance::<N>(room, standby, standby.active);
        let cover_ticket = room
            .scenes
            .as_ref()
            .filter(|_| room.supports_scene_controls())
            .map(|s| {
                s.curtain_frame(
                    &mut programme,
                    (!standby.active).then(|| standby.revision()),
                )
            });
        programme.time_captures(sample, standby.active, room.scenes.as_ref());
        let picture_time = if room.config.test_pattern.is_some() {
            orange_program::scene::timing::pattern_time(
                sample,
                levels.effects.test_video_ms,
                room.config.video.rate,
            )
        } else {
            sample
        };
        let pid = programme.host_pid();
        let ready = pid.is_some() && !standby.active;
        if let Some(voice) = &room.voice
            && previous_pid.is_some()
            && previous_pid != pid
        {
            voice.cancel();
            track = Track::default();
        }
        let (
            revision,
            HostBlock {
                pcm: mut role_pcm,
                mut mouth,
                scripted,
                reserved,
            },
        ) = host_audio::<N>(
            room,
            &mut track,
            &mut opening,
            sample,
            ready,
            captions,
            levels.effects.presenter_ms,
        )?;
        previous_pid = pid;
        // One decision drives the mix, the presenter's mouth and both canvases.
        let card = room
            .cards
            .as_ref()
            .and_then(|c| c.frame(room, sample, standby, &mut role_pcm));
        let linked = room.scenes.as_ref().and_then(|s| {
            s.linked_frame(
                sample,
                (!standby.active).then_some(standby.revision()),
                card.is_some() || room.cards.as_ref().is_some_and(|c| c.occupied()),
                (room.voice.is_none() || !reserved).then_some(&mut role_pcm),
                levels.effects.presenter_ms,
            )
        });
        let card = card.or_else(|| {
            linked.map(|(graphic, level)| {
                if let Some(level) = level {
                    mouth = level;
                }
                graphic
            })
        });
        let pose = room.gestures.picture(
            room,
            standby,
            revision,
            programme.presenter(),
            orange_avatar::layer::pose(sample, mouth),
            crate::gestures::Cues {
                script: scripted.as_ref().and_then(|b| b.gesture_frame),
                reaction: card.as_ref().and_then(|f| f.reaction),
            },
        );
        let matching_pose = programme.live_pose(pose);
        inputs.input_release_gate(&room.standby, standby);
        let mixed = if room.scenes.is_some() {
            inputs.mix_scene(sample, &pcm, &role_pcm)
        } else {
            inputs.render(sample, &pcm, None)
        };
        let sending = monitor::has_sending_target();
        let writing = room.recorder.writing_epoch();
        inputs.observe_sound(sample, &mixed, sending, writing);
        let audible = mixed.role_audible(sending, writing.is_some());
        let sound = audio.frame(sample, &mixed, &room.recorder)?;
        let caption = scripted
            .as_ref()
            .and_then(|b| b.caption.as_ref())
            .or(track.caption.as_ref());
        let layout = room.live_captions.as_ref().map(|c| c.frame(sample));
        let paint_start = Instant::now();
        for variant in &mut variants {
            if !standby.active {
                programme.paint(variant.canvas, picture_time, &mut variant.rgba);
                if variant.clean_only {
                    programme.paint_clean(variant.canvas, picture_time, &mut variant.rgba);
                } else {
                    if let Some(clean) = &mut variant.private {
                        programme.paint_clean(variant.canvas, picture_time, &mut clean.pixels);
                        if let Some(ticket) = &cover_ticket {
                            ticket.masks.paint(
                                variant.canvas,
                                room.config.video.resolution,
                                &mut clean.pixels,
                            )?;
                        }
                        programme.paint_credit(variant.canvas, &mut clean.pixels)?;
                    }
                    if let Some(graphic) = &card {
                        graphic.paint(variant.canvas, &mut variant.rgba);
                    }
                    if ready && let (Some(cue), Some(overlay)) = (caption, &mut variant.captions) {
                        if let Some(layout) = layout {
                            overlay.configure(layout.view(variant.canvas))?;
                        }
                        overlay.paint(
                            cue,
                            &mut variant.rgba,
                            card.as_ref().map(|frame| frame.graphic(variant.canvas)),
                        );
                    }
                }
                if let Some(ticket) = &cover_ticket {
                    ticket.masks.paint(
                        variant.canvas,
                        room.config.video.resolution,
                        &mut variant.rgba,
                    )?;
                }
                programme.paint_credit(variant.canvas, &mut variant.rgba)?;
            }
            variant.cover(standby.active);
            emergency.paint(variant);
            if standby.active
                && let Some(standin) = &mut backup
            {
                standin.paint(variant.canvas, backup_sample, &mut variant.rgba);
            }
            // Standby always wins, including opaque replacement scenes.
            if standby.active
                && let Some(clean) = &mut variant.private
            {
                clean.pixels.copy_from_slice(&variant.rgba);
            }
            variant.prepare(room, tick, sample, &mixed);
        }
        capture_still(still, &variants, sample);
        if room.local_standby {
            room.picture_watch.observe(&room.config, &variants, sample);
        }
        let publish_start = Instant::now();
        let delivery = publish(&mut variants, &sound, sample, &mixed.recording.pcm)?;
        room.gestures
            .encoded(sample, delivery.all && ready && matching_pose);
        timing.observe(
            room.config.video.rate,
            [
                paint_start.duration_since(frame_start),
                publish_start.duration_since(paint_start),
                publish_start.elapsed(),
            ],
        );
        if let Some(voice) = &room.voice {
            track.encoded(voice, delivery.any, ready && audible, &role_pcm);
        }
        if let (Some(player), Some(block)) = (&room.script, &scripted) {
            player.encoded(block);
        }
        if standby.active {
            backup_sample += N as u64;
        }
        if delivery.all {
            if team_audio {
                room.mixer
                    .publish_team_fade(standby.revision(), sample + N as u64);
            }
            if let Some(ticket) = cover_ticket
                && let Some(s) = &room.scenes
            {
                s.curtain_published(ticket, sample);
            }
            room.standby.encoded(standby, sample, false);
            if room.local_handoff {
                room.handoff.encoded(revision, sample);
            }
        }
        if delivery.all
            && let Some(s) = &room.scenes
            && let Some(version) = s.published(&programme.current.scene, sample)
        {
            monitor::report(
                json!({"scene_event":{"id":programme.current.scene.id,"version":version,"sample_48k":sample,"transition":programme.current.transition}}),
            );
        }
        measured_frames += 1;
        let elapsed = measured_since.elapsed();
        if tick == 0 || elapsed >= Duration::from_secs(1) {
            let actual_fps =
                (tick != 0).then(|| f64::from(measured_frames) / elapsed.as_secs_f64());
            monitor::report(json!({"programme":{
                "frame":tick, "sample_48k":sample, "rendering":true, "actual_fps":actual_fps, "frame_work":timing.work,"peak_frame":timing.peak,
                "parallel_video_encoders":parallel_count(&variants),
                "renderer_pid":pid,"mouth":mouth,"host_available":ready,
                "profile":room.config.video,"encoder_health":encoder_health(&variants),
                "video_encoders":variants.iter().map(|v|usize::from(!v.failed)+usize::from(v.private.is_some())).sum::<usize>(),
                "clean_recording_canvas":room.config.clean_canvas(),
                "audio_encoders":audio.count()
            }}));
            measured_since = Instant::now();
            measured_frames = 0;
        }
        tick += 1;
    }
    finish_audio(&mut variants, &mut audio, &room.recorder, tick * N as u64)
}

use crate::config::NativeSource;
use crate::encode::{AudioEncoder, FRAME_SAMPLES, RATE, VideoEncoder};
use crate::ingest::Room;
use crate::live_voice::Track;
use crate::rtmp::{Feed, Message};
use crate::{monitor, output};
use orange_avatar::{FrameRequest, Session};
use orange_program::canvas::Canvas;
use serde_json::json;
use std::collections::BTreeMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
struct Variant {
    captions: Option<crate::captions::Overlay>,
    canvas: Canvas,
    encoder: VideoEncoder,
    feed: Feed,
    rgba: Vec<u8>,
}

struct Renderer {
    _child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}
impl Renderer {
    async fn open(source: &NativeSource, views: &[[u32; 2]]) -> Result<Self> {
        let exe = std::env::current_exe()?.with_file_name("orange-avatar-worker.exe");
        let mut child = Command::new(exe)
            .creation_flags(0x08000000)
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

pub async fn run(room: Arc<Room>, source: NativeSource, stop: watch::Receiver<bool>) {
    let mut feeds = BTreeMap::new();
    let mut outputs = JoinSet::new();
    for (d, enabled) in room.config.destinations.iter().zip(&room.switches) {
        let canvas = d.canvas.unwrap_or_default();
        let feed = feeds.entry(canvas).or_insert_with(Feed::new);
        monitor::report(json!({"destination":d.id,"canvas":canvas}));
        outputs.spawn(output::run(d.clone(), feed.clone(), enabled.subscribe()));
    }
    let result = tokio::task::spawn_blocking(move || -> Result<()> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        rt.block_on(produce(room, source, feeds, stop))
    })
    .await;
    outputs.shutdown().await;
    match result {
        Ok(Ok(())) => monitor::report(json!({"source":"idle"})),
        Ok(Err(e)) => monitor::report(json!({"source":"failed","source_error":e.to_string()})),
        Err(_) => monitor::report(json!({"source":"failed","source_error":"节目编码进程意外退出"})),
    }
}

async fn produce(
    room: Arc<Room>,
    source: NativeSource,
    feeds: BTreeMap<Canvas, Feed>,
    mut stop: watch::Receiver<bool>,
) -> Result<()> {
    let mut audio = AudioEncoder::new()?;
    let mut variants = Vec::new();
    let mut views = Vec::new();
    let font = source
        .rundown
        .show_captions
        .then(crate::captions::system_font)
        .transpose()?;
    for (canvas, feed) in feeds {
        let (w, h) = canvas.size();
        let encoder = VideoEncoder::new(w, h)?;
        feed.send(encoder.header()?)?;
        feed.send(audio.header()?)?;
        let mut metadata = rml_rtmp::sessions::StreamMetadata::new();
        metadata.video_width = Some(w);
        metadata.video_height = Some(h);
        metadata.video_frame_rate = Some(25.);
        metadata.audio_sample_rate = Some(RATE as u32);
        metadata.audio_channels = Some(1);
        metadata.audio_codec_id = Some(10);
        metadata.video_codec_id = Some(7);
        feed.send(Message::Metadata(metadata))?;
        views.push([w, h]);
        variants.push(Variant {
            captions: font
                .as_ref()
                .map(|f| crate::captions::Overlay::new(f.clone(), canvas)),
            canvas,
            encoder,
            feed,
            rgba: vec![0; (w * h * 4) as usize],
        });
    }
    let mut renderer =
        Some(timeout(Duration::from_secs(10), Renderer::open(&source, &views)).await??);
    let voice = room
        .voice
        .as_ref()
        .ok_or("native speech controller unavailable")?;
    let mut opening = (room.script.is_none() && !source.opening.trim().is_empty())
        .then(|| source.opening.clone());
    let mut track = Track::default();
    let mut tick = 0u64;
    let mut deadline = Instant::now();
    let mut retry = deadline;
    let mut restarting = JoinSet::new();
    let mut measured_since = deadline;
    let mut measured_frames = 0u32;
    monitor::report(json!({"source":"publishing"}));
    loop {
        if *stop.borrow() {
            return Ok(());
        }
        tokio::select! {
            _=stop.changed()=>return Ok(()),
            _=tokio::time::sleep_until(deadline)=>()
        }
        if opening.is_some()
            && monitor::has_sending_target()
            && let Some(text) = opening.take()
        {
            voice.submit("opening".into(), crate::live_voice::Prompt::Say(text), true)?;
        }
        let (voice_pcm, voice_mouth, manual) =
            track.block(voice, tick * FRAME_SAMPLES as u64, font.is_some());
        let scripted = room.script.as_ref().and_then(|p| {
            p.block(
                manual,
                monitor::has_sending_target(),
                tick * FRAME_SAMPLES as u64,
                font.is_some(),
            )
        });
        let (pcm, mouth) = scripted
            .as_ref()
            .map_or((&voice_pcm, voice_mouth), |b| (&b.pcm, b.mouth));
        let pose = FrameRequest {
            sample_48k: tick * FRAME_SAMPLES as u64,
            mouth,
            blink: tick % 90 < 3,
            greeting: false,
            greeting_ms: 0,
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
        if let Some(r) = &mut renderer
            && !matches!(
                timeout(Duration::from_millis(160), r.frame(pose, &mut variants)).await,
                Ok(Ok(()))
            )
        {
            renderer = None;
            voice.cancel();
            retry = Instant::now() + Duration::from_secs(2);
            for pixel in variants
                .iter_mut()
                .flat_map(|v| v.rgba.as_chunks_mut::<4>().0)
            {
                pixel.copy_from_slice(&[35, 40, 38, 255]);
            }
            monitor::report(
                json!({"programme":{"frame":tick,"rendering":false,"state":"fallback"}}),
            );
        }
        // While the actor is unavailable, keep a continuous neutral slate and silent programme.
        let silence = [0; FRAME_SAMPLES];
        let programme_pcm = if renderer.is_some() { pcm } else { &silence };
        let sound = audio.frame(programme_pcm)?;
        let caption = scripted
            .as_ref()
            .and_then(|b| b.caption.as_ref())
            .or(track.caption.as_ref());
        for v in &mut variants {
            if renderer.is_some()
                && let (Some(cue), Some(overlay)) = (caption, &mut v.captions)
            {
                overlay.paint(cue, &mut v.rgba);
            }
            if tick.is_multiple_of(5) {
                monitor::preview_frame(pose.sample_48k, &v.rgba, v.canvas);
            }
            room.listen
                .publish(v.canvas, pose.sample_48k, programme_pcm, &v.rgba);
            for packet in v.encoder.frame(&v.rgba)? {
                v.feed.send(packet)?;
            }
            for packet in &sound {
                v.feed.send(packet.clone())?;
            }
        }
        track.encoded(
            voice,
            renderer.is_some(),
            programme_pcm.iter().all(|&v| v == 0),
        );
        if renderer.is_some()
            && let (Some(player), Some(block)) = (&room.script, &scripted)
        {
            player.encoded(block);
        }
        measured_frames += 1;
        let window = measured_since.elapsed();
        if (tick == 0 || window >= Duration::from_secs(1))
            && let Some(r) = &renderer
        {
            let fps = (window >= Duration::from_secs(1))
                .then(|| f64::from(measured_frames) / window.as_secs_f64());
            monitor::report(
                json!({"programme":{"frame":tick,"sample_48k":pose.sample_48k,"rendering":true,"mouth":mouth,"renderer_pid":r._child.id(),"actual_fps":fps,"video_encoders":variants.len(),"audio_encoders":1}}),
            );
            measured_since = Instant::now();
            measured_frames = 0;
        }
        tick += 1;
        deadline += Duration::from_millis(40);
        if Instant::now().saturating_duration_since(deadline) > Duration::from_millis(400) {
            deadline = Instant::now();
        }
    }
}

//! Prepare one closed GOP for a deterministic opening before the mixer
//! and programme clocks start. No feed, audio path or recording is touched.
use super::{Canvas, Codec, Instant, Lane, Message, Request, Result, State, Timing};
use crate::scenes::OnAir;
use orange_program::scene::{Input, Scene};
#[cfg(test)]
mod tests;

const SECOND: u64 = crate::encode::RATE as u64;

#[derive(serde::Serialize)]
pub(super) struct Report {
    frames: u64,
    renders: u64,
    elapsed_us: u64,
    ready: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    join_frame: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opening {
    Live,
    Still,
    Sweep,
}

// Match the compositor's per-layout visibility and audio-only exclusions.
// A clean view can also omit a moving overlay. An avatar's required credit
// is painted after the clean pass, so a visible avatar still needs live input.
fn opening(scene: &Scene, canvas: Canvas, clean: bool) -> Opening {
    let mut kind = Opening::Still;
    for layer in &scene.layers {
        let layout = layer.layout(canvas);
        if !layout.visible || layout.opacity == 0 {
            continue;
        }
        if matches!(layer.input, Input::Avatar { .. }) {
            return Opening::Live;
        }
        if clean && layer.overlay {
            continue;
        }
        if let Input::Media { clip } = &layer.input
            && !clip.file.format.video()
        {
            continue;
        }
        if layer.motion.get(canvas).is_some() || layer.ticker.is_some() {
            return Opening::Live;
        }
        match layer.input {
            Input::Pattern => kind = Opening::Sweep,
            Input::Solid { .. } | Input::Image { .. } | Input::Text { .. } => {}
            _ => return Opening::Live,
        }
    }
    kind
}

#[cfg(target_os = "macos")]
pub(in crate::native) fn prepare(
    programme: &mut OnAir,
    variants: &mut [super::super::Variant],
    room: &crate::ingest::Room,
    stop: &tokio::sync::watch::Receiver<bool>,
) {
    use super::super::Encoder;
    if room.config.team_switch.is_some()
        || room
            .config
            .mix
            .as_ref()
            .is_some_and(|mix| mix.levels.effects.test_video_ms != 0)
    {
        return;
    }
    let mut targets = Vec::new();
    for variant in variants {
        if !room
            .config
            .opening_inputs
            .masks
            .rows(variant.canvas)
            .is_empty()
        {
            continue;
        }
        if let Encoder::Concurrent(lane) = &mut variant.encoder {
            targets.push(Target::new(
                variant.canvas,
                variant.clean_only,
                &mut lane.codec,
                &mut variant.rgba,
            ));
        }
        if let Some(clean) = &mut variant.private {
            targets.push(Target::new(
                variant.canvas,
                true,
                &mut clean.encoder.codec,
                &mut clean.pixels,
            ));
        }
    }
    prime(
        programme,
        &mut targets,
        std::time::Duration::from_millis(1500),
        || *stop.borrow() || room.standby.permit().is_err(),
    );
}

pub(super) struct Target<'a> {
    canvas: Canvas,
    clean: bool,
    lane: &'a mut Lane,
    pixels: &'a mut Vec<u8>,
    opening: Opening,
    renders: u64,
    failed: bool,
}
impl<'a> Target<'a> {
    fn active(&self) -> bool {
        self.opening != Opening::Live && !self.failed
    }

    pub(super) fn new(
        canvas: Canvas,
        clean: bool,
        lane: &'a mut Lane,
        pixels: &'a mut Vec<u8>,
    ) -> Self {
        Self {
            canvas,
            clean,
            lane,
            pixels,
            opening: Opening::Live,
            renders: 0,
            failed: false,
        }
    }
}

pub(super) fn prime(
    programme: &mut OnAir,
    targets: &mut [Target<'_>],
    budget: std::time::Duration,
    cancelled: impl Fn() -> bool,
) {
    if targets.is_empty() || cancelled() {
        return;
    }
    let step = targets[0].lane.step;
    if targets.iter().any(|t| {
        t.lane.step != step
            || t.lane.next != 0
            || t.lane.state != State::Idle
            || t.lane.timing.opening.is_some()
    }) {
        return;
    }
    for target in targets.iter_mut() {
        target.opening = opening(&programme.current.scene, target.canvas, target.clean);
    }
    let start = Instant::now();
    let until = start + budget;
    for i in 0..SECOND / step {
        if Instant::now() >= until || cancelled() || !targets.iter().any(Target::active) {
            break;
        }
        let at = i * step;
        // Keep one outstanding picture per lane with a shared startup deadline.
        for target in targets.iter_mut().filter(|t| t.active()) {
            // The codec returns ownership of the unmodified RGBA buffer.
            // Still layouts need one composition, but every AVC picture is
            // encoded in sequence. A sweep needs its exact phase on each tick.
            if i == 0 || target.opening == Opening::Sweep {
                programme.paint(target.canvas, at, target.pixels);
                if target.clean {
                    programme.paint_clean(target.canvas, at, target.pixels);
                }
                target.renders += 1;
            }
            target.failed = Instant::now() >= until
                || target
                    .lane
                    .submit(
                        at,
                        target.pixels,
                        target.opening == Opening::Sweep && i == SECOND / step / 2,
                    )
                    .is_err();
        }
        for target in targets.iter_mut().filter(|t| t.active()) {
            target.failed = target.lane.finish(at, target.pixels, until).is_err();
        }
    }
    let elapsed_us = start.elapsed().as_micros() as u64;
    for target in targets {
        let lane = &mut target.lane;
        if lane.next == 0 {
            continue;
        }
        let ready = !target.failed && lane.next == SECOND && lane.cache.ready();
        if !ready {
            lane.cache = Default::default();
            lane.request_keyframe();
        }
        if lane.state == State::Late {
            lane.state = State::LateOpening;
        }
        lane.next = 0;
        lane.timing = Timing {
            opening: Some(Report {
                frames: lane.timing.replies,
                renders: target.renders,
                elapsed_us,
                ready,
                join_frame: lane.cache.join_frame(),
            }),
            hardware: lane.timing.hardware,
            ..Default::default()
        };
    }
}

// The native codec has consumed up to one second. Keep its PTS monotonic
// even after an abandoned prefix. Only the codec sees this offset. The
// first native picture and every return from reuse must be independent.
pub(super) fn encode(codec: &mut impl Codec, request: &Request) -> Result<Vec<Message>> {
    let at = request
        .at
        .checked_add(SECOND)
        .ok_or("opening clock overflow")?;
    let key = request.key || request.at == 0;
    let mut packets = codec.compress(&request.pixels, at, key)?;
    match packets.as_mut_slice() {
        [Message::Video(ms, data)]
            if *ms == (at / 48) as u32 && (!key || data.starts_with(&[0x17, 1])) =>
        {
            *ms = (request.at / 48) as u32;
        }
        _ => return Err("invalid access unit after opening preparation".into()),
    }
    Ok(packets)
}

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
    elapsed_us: u64,
    ready: bool,
}

fn predictable(scene: &Scene) -> bool {
    scene.layers.iter().all(|layer| {
        matches!(
            layer.input,
            Input::Pattern | Input::Solid { .. } | Input::Image { .. } | Input::Text { .. }
        ) && layer.motion.empty()
            && layer.ticker.is_none()
    })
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
        || !room.config.opening_inputs.masks.is_empty()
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
    failed: bool,
}
impl<'a> Target<'a> {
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
    if targets.is_empty() || !predictable(&programme.current.scene) || cancelled() {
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
    let start = Instant::now();
    let until = start + budget;
    for i in 0..SECOND / step {
        if Instant::now() >= until || cancelled() || targets.iter().all(|t| t.failed) {
            break;
        }
        let at = i * step;
        // Keep one outstanding picture per lane. A slow layout shares
        // the same startup deadline as its siblings.
        for target in targets.iter_mut().filter(|t| !t.failed) {
            programme.paint(target.canvas, at, target.pixels);
            if target.clean {
                programme.paint_clean(target.canvas, at, target.pixels);
            }
            target.failed =
                Instant::now() >= until || target.lane.begin(at, target.pixels).is_err();
        }
        for target in targets.iter_mut().filter(|t| !t.failed) {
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
                elapsed_us,
                ready,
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

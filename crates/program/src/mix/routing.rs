//! Per-destination sums with independent ducking, limiter and input histories.
use super::{DuckTrigger, Levels, Meter, SceneMix};
use crate::monitor_feed::{RATE, SAMPLES};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channels {
    pub programme: bool,
    pub presenter: bool,
    pub microphone: bool,
    pub system: bool,
}
impl Default for Channels {
    fn default() -> Self {
        Self {
            programme: true,
            presenter: true,
            microphone: true,
            system: true,
        }
    }
}
impl Channels {
    /// Apply the same send switches when mixing and reviewing output routes.
    pub fn apply(self, mut l: Levels) -> Levels {
        l.programme.muted |= !self.programme;
        l.presenter.muted |= !self.presenter;
        l.microphone.muted |= !self.microphone;
        l.system.muted |= !self.system;
        l
    }
}

// The whole matrix is optional for old clients. Once supplied, all three
// columns and every source in them are required. Never infer a missing send.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Routes {
    pub stream: Channels,
    pub recording: Channels,
    pub monitor: Channels,
}
impl Routes {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Input position in millionths of a sample. The same mapping is used when
/// interpolating device PCM and fencing captured audio on a route change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputClock {
    pub phase: u32,
    pub ppm: i32,
}
impl InputClock {
    pub const UNIT: u64 = 1_000_000;
    fn step(self) -> u64 {
        Self::UNIT.saturating_add_signed(i64::from(self.ppm)).max(1)
    }
    pub fn position(self, n: usize) -> (usize, u32) {
        let pos = u64::from(self.phase) + n as u64 * self.step();
        ((pos / Self::UNIT) as usize, (pos % Self::UNIT) as u32)
    }
    fn mask<const N: usize>(self, pcm: &mut [i16; N], skip: &mut usize, consumed: usize) {
        if *skip == 0 {
            return;
        }
        // Never include even a fraction of the last pre-enable sample.
        let boundary = (*skip as u64)
            .saturating_mul(Self::UNIT)
            .saturating_sub(u64::from(self.phase));
        let count = (boundary.div_ceil(self.step()) as usize).min(N);
        pcm[..count].fill(0);
        *skip = skip.saturating_sub(consumed);
    }
}

pub struct InputBlock<const N: usize = SAMPLES> {
    pub clock: InputClock,
    pub pcm: [i16; N],
    pub reset: bool,
    /// Endpoint samples already captured before this read, including the block.
    pub queued: usize,
    pub consumed: usize,
}
impl<const N: usize> Default for InputBlock<N> {
    fn default() -> Self {
        Self {
            pcm: [0; N],
            reset: true,
            clock: InputClock::default(),
            queued: 0,
            consumed: 0,
        }
    }
}
pub struct OutputBlock<const N: usize = SAMPLES> {
    pub pcm: [i16; N],
    pub meter: Meter,
    pub role_enabled: bool,
}
pub struct Outputs<const N: usize = SAMPLES> {
    pub stream: OutputBlock<N>,
    pub recording: OutputBlock<N>,
    pub monitor: OutputBlock<N>,
}
impl<const N: usize> Outputs<N> {
    pub fn role_audible(&self, streaming: bool, recording: bool) -> bool {
        (streaming && self.stream.role_enabled) || (recording && self.recording.role_enabled)
    }
}

#[derive(Default)]
struct Bus {
    mixer: SceneMix,
    loudness: super::loudness::Analyzer,
    last: Option<Channels>,
    media_skip: usize,
    mic_skip: usize,
    system_skip: usize,
}
fn mask_prefix<T: Default>(samples: &mut [T], skip: &mut usize) {
    let n = samples.len().min(*skip);
    samples[..n].fill_with(T::default);
    *skip -= n;
}
impl Bus {
    fn render<const N: usize>(
        &mut self,
        channels: Channels,
        levels: Levels,
        media: &[i32; N],
        role: Option<&[i16; N]>,
        inputs: (&InputBlock<N>, &InputBlock<N>),
        ramp: Option<super::memory::fade::Ramp>,
    ) -> OutputBlock<N> {
        let (mic, system) = inputs;
        let mut l = channels.apply(levels);
        if role.is_none() {
            l.duck_background = false;
        }
        if mic.reset {
            self.mixer.reset_mic();
        }
        if system.reset {
            self.mixer.reset_system();
        }
        if let Some(old) = self.last {
            // Gain envelopes belong to the sources that drove them, whereas
            // input delays belong to each device. Keep unaffected delays.
            if old != channels {
                self.mixer.limiter = Default::default();
            }
            if (old.presenter != channels.presenter
                && levels.ducking.trigger != DuckTrigger::Microphone)
                || (old.microphone != channels.microphone
                    && levels.ducking.trigger != DuckTrigger::Presenter)
            {
                self.mixer.duck = Default::default();
            }
            if channels.programme && !old.programme {
                self.media_skip = usize::from(levels.effects.media_ms) * RATE as usize / 1000;
            }
            if channels.microphone && !old.microphone {
                self.mic_skip = mic.queued;
            }
            if channels.system && !old.system {
                self.system_skip = system.queued;
            }
        }
        self.last = Some(channels);
        let mut source = *media;
        let mut microphone = mic.pcm;
        let mut desktop = system.pcm;
        mask_prefix(&mut source, &mut self.media_skip);
        mic.clock
            .mask(&mut microphone, &mut self.mic_skip, mic.consumed);
        system
            .clock
            .mask(&mut desktop, &mut self.system_skip, system.consumed);
        let (pcm, mut meter) = self.mixer.render_fading(
            l,
            &source,
            role.unwrap_or(&[0; N]),
            &microphone,
            &desktop,
            ramp,
        );
        meter.loudness = Some(self.loudness.push(&pcm));
        let role_enabled = if role.is_some() {
            !l.mute_all && l.presenter.gain() > 0
        } else {
            l.programme_audible()
        };
        OutputBlock {
            pcm,
            meter,
            role_enabled,
        }
    }
}

#[derive(Default)]
pub struct Router {
    stream: Bus,
    recording: Bus,
    monitor: Bus,
}
impl Router {
    /// Rehearsal only. Leave delays, gain envelopes and sends intact.
    pub fn reset_loudness(&mut self) {
        for bus in [&mut self.stream, &mut self.recording, &mut self.monitor] {
            bus.loudness = Default::default();
        }
    }
    pub fn mix<const N: usize>(
        &mut self,
        levels: Levels,
        media: &super::MediaBuses<N>,
        role: Option<&[i16; N]>,
        mic: &InputBlock<N>,
        system: &InputBlock<N>,
    ) -> Outputs<N> {
        self.mix_fading(levels, media, role, mic, system, None)
    }

    pub fn mix_fading<const N: usize>(
        &mut self,
        levels: Levels,
        media: &super::MediaBuses<N>,
        role: Option<&[i16; N]>,
        mic: &InputBlock<N>,
        system: &InputBlock<N>,
        fade: Option<super::memory::Fade>,
    ) -> Outputs<N> {
        let render = |bus: &mut Bus, c, i: usize| {
            let ramp = fade.and_then(|f| {
                let r = f.from.routes;
                f.ramp([r.stream, r.recording, r.monitor][i])
            });
            bus.render(c, levels, &media[i], role, (mic, system), ramp)
        };
        Outputs {
            stream: render(&mut self.stream, levels.routes.stream, 0),
            recording: render(&mut self.recording, levels.routes.recording, 1),
            monitor: render(&mut self.monitor, levels.routes.monitor, 2),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(v: i16) -> InputBlock {
        InputBlock {
            pcm: [v; SAMPLES],
            clock: InputClock::default(),
            consumed: SAMPLES,
            queued: SAMPLES,
            reset: false,
        }
    }
    #[test]
    fn route_reopen_masks_fractional_device_positions_without_affecting_recording() {
        for ppm in [-1500, 1500] {
            let mut router = Router::default();
            let mut levels = Levels::default();
            levels.routes.stream.microphone = false;
            levels.routes.monitor.system = false;
            let mut mic = input(100);
            let mut system = input(300);
            router.mix(levels, &[[0; SAMPLES]; 3], None, &mic, &system);
            levels.routes = Routes::default();
            let clock = InputClock {
                ppm,
                phase: 400_000,
            };
            let (consumed, phase) = clock.position(SAMPLES);
            for device in [&mut mic, &mut system] {
                device.queued = consumed + 1200;
                device.consumed = consumed;
                device.clock = clock;
            }
            let out = router.mix(levels, &[[0; SAMPLES]; 3], None, &mic, &system);
            assert_eq!(out.stream.pcm, [300; SAMPLES]);
            assert_eq!(out.monitor.pcm, [100; SAMPLES]);
            let next = InputClock { ppm, phase };
            mic.clock = next;
            system.clock = next;
            let out = router.mix(levels, &[[0; SAMPLES]; 3], None, &mic, &system);
            assert_eq!(out.recording.pcm, [400; SAMPLES]);
            for i in 0..SAMPLES {
                let old = next.position(i).0 < 1200;
                assert_eq!(out.stream.pcm[i], if old { 300 } else { 400 });
                assert_eq!(out.monitor.pcm[i], if old { 100 } else { 400 });
            }
        }
    }
    #[test]
    fn every_channel_subset_mixes_independently_and_master_mute_is_final() {
        let mut r = Router::default();
        let mut l = Levels::default();
        let select = |mask: u8| Channels {
            programme: mask & 1 != 0,
            presenter: mask & 2 != 0,
            microphone: mask & 4 != 0,
            system: mask & 8 != 0,
        };
        for mask in 0..16u8 {
            let different = (mask + 5) % 16;
            let solo = (mask + 10) % 16;
            l.routes = Routes {
                stream: select(mask),
                recording: select(different),
                monitor: select(solo),
            };
            // First frame after opening a live input discards capture backlog.
            for _ in 0..2 {
                r.mix(
                    l,
                    &[[100; SAMPLES]; 3],
                    Some(&[200; SAMPLES]),
                    &input(400),
                    &input(800),
                );
            }
            let out = r.mix(
                l,
                &[[100; SAMPLES]; 3],
                Some(&[200; SAMPLES]),
                &input(400),
                &input(800),
            );
            for (bus, m) in [
                (&out.stream, mask),
                (&out.recording, different),
                (&out.monitor, solo),
            ] {
                assert!(bus.pcm.iter().all(|&v| v == 100 * i16::from(m)));
                assert_eq!(bus.meter.output, u16::from(m) * 100);
            }
            assert_eq!(out.role_audible(true, false), mask & 2 != 0);
            assert_eq!(out.role_audible(false, true), different & 2 != 0);
            assert!(!out.role_audible(false, false));
        }
        l.mute_all = true;
        let out = r.mix(
            l,
            &[[100; SAMPLES]; 3],
            Some(&[200; SAMPLES]),
            &input(400),
            &input(800),
        );
        for bus in [out.stream, out.recording, out.monitor] {
            assert!(bus.pcm.iter().all(|&v| v == 0));
            assert!(!bus.role_enabled);
        }
    }
    #[test]
    fn reopening_one_send_discards_old_device_and_media_without_interrupting_the_rest() {
        let mut r = Router::default();
        let mut l = Levels::default();
        l.effects.media_ms = 65;
        l.effects.mic_ms = 20;
        l.routes.stream.programme = false;
        l.routes.stream.microphone = false;
        let mut run = |l, queued| {
            let mut mic = input(600);
            mic.queued = queued;
            r.mix(l, &[[100; SAMPLES]; 3], None, &mic, &input(0))
        };
        assert_eq!(run(l, SAMPLES).stream.pcm, [0; SAMPLES]);
        l.routes.stream = Channels::default();
        let first = run(l, SAMPLES + 480);
        assert_eq!(first.stream.pcm, [0; SAMPLES]);
        assert_eq!(first.recording.pcm, [700; SAMPLES]);
        let next = run(l, SAMPLES);
        assert!(next.stream.pcm[..1200].iter().all(|&s| s == 0));
        assert!(next.stream.pcm[1200..1440].iter().all(|&s| s == 100));
        assert!(next.stream.pcm[1440..].iter().all(|&s| s == 700));
        assert_eq!(next.monitor.pcm, [700; SAMPLES]);
    }
    #[test]
    fn monitoring_speech_cannot_trigger_stream_ducking_or_limiting() {
        let mut r = Router::default();
        let mut l = Levels {
            duck_background: true,
            ..Default::default()
        };
        l.effects.ceiling_db = Some(-3);
        l.routes.stream.presenter = false;
        l.routes.recording.presenter = false;
        l.routes.monitor.programme = false;
        for _ in 0..5 {
            let out = r.mix(
                l,
                &[[15000; SAMPLES]; 3],
                Some(&[30000; SAMPLES]),
                &input(0),
                &input(0),
            );
            assert_eq!(out.stream.pcm, [15000; SAMPLES]);
            assert_eq!(out.recording.pcm, out.stream.pcm);
            assert_eq!(out.stream.meter.reduction_percent, 0);
            assert!(out.monitor.meter.limit_reduction_percent > 0);
            assert!(!out.role_audible(true, true));
        }
    }
    #[test]
    fn replacing_speech_by_music_discards_only_the_changed_outputs_gain_history() {
        let mut router = Router::default();
        let mut levels = Levels {
            duck_background: true,
            ..Default::default()
        };
        levels.effects.ceiling_db = Some(-6);
        levels.routes.recording.programme = false;
        let mut render = |l| {
            router.mix(
                l,
                &[[8000; SAMPLES]; 3],
                Some(&[30000; SAMPLES]),
                &input(0),
                &input(0),
            )
        };
        for _ in 0..4 {
            render(levels);
        }
        levels.routes.recording.programme = true;
        levels.routes.recording.presenter = false;
        let after = render(levels);
        assert_eq!(after.recording.pcm, [8000; SAMPLES]);
        assert_eq!(after.recording.meter.limit_reduction_percent, 0);
        assert_eq!(after.recording.meter.reduction_percent, 0);
        assert_eq!(after.stream.meter.reduction_percent, 75);
        assert_eq!(after.monitor.meter.reduction_percent, 75);
        assert!(after.stream.meter.limit_reduction_percent > 0);
    }

    #[test]
    fn incomplete_routes_are_not_silently_enabled() {
        let mut v = serde_json::to_value(Routes::default()).unwrap();
        v["stream"].as_object_mut().unwrap().remove("microphone");
        assert!(serde_json::from_value::<Routes>(v).is_err());
    }
}

//! The live programme and operator playback have separate gain stages.
use serde::{Deserialize, Serialize};
/// Wide media sums, ordered as stream, recording and monitor.
pub type MediaBuses<const N: usize = { crate::monitor_feed::SAMPLES }> = [[i32; N]; 3];
mod compression;
pub use compression::Compressor;
use compression::Envelope;
mod ducking;
pub mod input_mute;
pub mod loudness;
pub mod media_fade;
pub mod memory;
pub mod silence;
use ducking::Duck;
pub use ducking::{DuckTarget, DuckTrigger, Ducking};
mod effects;
mod equalizer;
pub use equalizer::SpeechEq;
use equalizer::Tone;
mod routing;
pub use effects::{Delay, Effects, MAX_MS};
use effects::{Limiter, Noise};
pub use routing::{Channels, InputBlock, InputClock, OutputBlock, Outputs, Router, Routes};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Fader {
    pub percent: u8,
    pub muted: bool,
}
impl Default for Fader {
    fn default() -> Self {
        Self {
            percent: 100,
            muted: false,
        }
    }
}
impl Fader {
    fn unity(&self) -> bool {
        *self == Self::default()
    }
    pub fn gain(self) -> i32 {
        if self.muted {
            0
        } else {
            i32::from(self.percent.min(150))
        }
    }
}
#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Levels {
    #[serde(default, skip_serializing_if = "Routes::is_default")]
    pub routes: Routes,
    #[serde(default, skip_serializing_if = "Effects::bypass")]
    pub effects: Effects,
    pub programme: Fader,
    #[serde(default, skip_serializing_if = "Fader::unity")]
    pub presenter: Fader,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub duck_background: bool,
    #[serde(default, skip_serializing_if = "Ducking::is_default")]
    pub ducking: Ducking,
    pub microphone: Fader,
    pub system: Fader,
    pub mute_all: bool,
}
impl Levels {
    pub fn valid(self) -> bool {
        self.effects.valid()
            && self.ducking.valid()
            && [self.programme, self.presenter, self.microphone, self.system]
                .iter()
                .all(|f| f.percent <= 150)
    }
    pub fn programme_audible(self) -> bool {
        !self.mute_all && self.programme.gain() > 0
    }
}

/// Explicit endpoint IDs, valid for this run only. Absence means no capture.
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mix {
    pub microphone: Option<String>,
    pub system: Option<String>,
    #[serde(default)]
    pub levels: Levels,
}
impl Mix {
    pub fn valid(&self) -> bool {
        self.levels.valid()
            && [self.microphone.as_deref(), self.system.as_deref()]
                .into_iter()
                .flatten()
                .all(|s| !s.trim().is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
    }
}
#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Meter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loudness: Option<loudness::Reading>,
    #[serde(default)]
    pub mic_reduction_percent: u8,
    #[serde(default)]
    pub mic_compression_db10: u16,
    #[serde(default)]
    pub presenter_compression_db10: u16,
    #[serde(default)]
    pub limit_reduction_percent: u8,
    pub programme: u16,
    #[serde(default)]
    pub presenter: u16,
    #[serde(default)]
    pub reduction_percent: u8,
    #[serde(default)]
    pub system_reduction_percent: u8,
    /// Highest 10 ms RMS among audible, selected speech inputs in the last block.
    #[serde(default)]
    pub duck_rms: u16,
    pub microphone: u16,
    pub system: u16,
    pub output: u16,
    pub clipped: bool,
}

pub fn combine<const N: usize>(
    levels: Levels,
    programme: &[i16; N],
    mic: &[i16; N],
    system: &[i16; N],
) -> ([i16; N], Meter) {
    SceneMix::default().render(
        Levels {
            duck_background: false,
            ..levels
        },
        programme,
        &[0; N],
        mic,
        system,
    )
}

/// Envelope state follows the 48 kHz programme clock, including across cuts.
/// No buffers are allocated on the audio thread.
#[derive(Default)]
pub struct SceneMix {
    mic_delay: Delay,
    system_delay: Delay,
    noise: Noise,
    mic_tone: Tone,
    presenter_tone: Tone,
    mic_compressor: Envelope,
    presenter_compressor: Envelope,
    limiter: Limiter,
    duck: Duck,
}
impl SceneMix {
    pub fn reset_mic(&mut self) {
        self.mic_delay.clear();
        self.duck.clear_mic();
        self.mic_compressor = Envelope::default();
        self.mic_tone = Tone::default();
        self.noise = Noise::default();
    }
    pub fn reset_system(&mut self) {
        self.system_delay.clear();
    }

    pub fn render<const N: usize>(
        &mut self,
        levels: Levels,
        programme: &[i16; N],
        presenter: &[i16; N],
        mic: &[i16; N],
        system: &[i16; N],
    ) -> ([i16; N], Meter) {
        self.render_bus(levels, &programme.map(i32::from), presenter, mic, system)
    }
    pub fn render_bus<const N: usize>(
        &mut self,
        levels: Levels,
        programme: &[i32; N],
        presenter: &[i16; N],
        mic: &[i16; N],
        system: &[i16; N],
    ) -> ([i16; N], Meter) {
        self.render_fading(levels, programme, presenter, mic, system, None)
    }

    fn render_fading<const N: usize>(
        &mut self,
        levels: Levels,
        programme: &[i32; N],
        presenter: &[i16; N],
        mic: &[i16; N],
        system: &[i16; N],
        ramp: Option<memory::fade::Ramp>,
    ) -> ([i16; N], Meter) {
        let mut meter = Meter::default();
        let [music_gain, voice_gain, mic_gain, system_gain] = [
            levels.programme,
            levels.presenter,
            levels.microphone,
            levels.system,
        ]
        .map(|f| i64::from(f.gain()));
        meter.microphone = mic.iter().map(|n| n.unsigned_abs()).max().unwrap_or(0);
        meter.system = system.iter().map(|n| n.unsigned_abs()).max().unwrap_or(0);
        let mut mic = *mic;
        let mut system = *system;
        if levels.mute_all || mic_gain == 0 {
            self.reset_mic();
        } else {
            if let Some(db) = levels.effects.noise_floor_db {
                meter.mic_reduction_percent = self.noise.apply(&mut mic, db);
            } else {
                self.noise = Noise::default();
            }
            self.mic_delay.apply(levels.effects.mic_ms, &mut mic);
            self.mic_tone.configure(levels.effects.mic_eq);
            meter.mic_compression_db10 = self
                .mic_compressor
                .apply(levels.effects.mic_compressor, &mut mic);
        }
        if levels.mute_all || system_gain == 0 {
            self.reset_system();
        } else {
            self.system_delay
                .apply(levels.effects.system_ms, &mut system);
        }
        let mut role = *presenter;
        let compression = if levels.mute_all || voice_gain == 0 {
            None
        } else {
            levels.effects.presenter_compressor
        };
        meter.presenter_compression_db10 = self.presenter_compressor.apply(compression, &mut role);
        // A cancelled turn supplies silence. Do not let the old voice ring
        // through the next silent block, a muted send or a standby cover.
        if levels.mute_all
            || voice_gain == 0
            || ((levels.effects.presenter_eq.is_some() || self.presenter_tone.active())
                && role.iter().all(|v| *v == 0))
        {
            self.presenter_tone = Tone::default();
        } else {
            self.presenter_tone.configure(levels.effects.presenter_eq);
        }
        let active = self.duck.begin(levels);
        let wide: [i32; N] = std::array::from_fn(|i| {
            meter.programme = meter
                .programme
                .max(programme[i].unsigned_abs().min(65535) as u16);
            meter.presenter = meter.presenter.max(presenter[i].unsigned_abs());
            if levels.mute_all {
                return 0;
            }
            let scale = |source, value, target| match ramp {
                Some(r) => r.scale(i, source, value, target),
                None => value * target,
            };
            let voice = scale(1, self.presenter_tone.process(role[i]), voice_gain);
            let microphone = scale(2, self.mic_tone.process(mic[i]), mic_gain);
            let [media_gain, desktop_gain] = if active {
                self.duck.gains(voice / 100, microphone / 100)
            } else {
                [Duck::UNITY; 2]
            };
            let sum = (scale(0, i64::from(programme[i]), music_gain) * media_gain / Duck::UNITY
                + voice
                + microphone
                + scale(3, i64::from(system[i]), system_gain) * desktop_gain / Duck::UNITY)
                / 100;
            sum.clamp(i32::MIN.into(), i32::MAX.into()) as i32
        });
        let mut output = [0; N];
        if let Some(db) = levels.effects.ceiling_db
            && !levels.mute_all
        {
            meter.limit_reduction_percent = self.limiter.apply(&wide, &mut output, db);
        } else {
            self.limiter = Limiter::default();
            for (s, &v) in output.iter_mut().zip(&wide) {
                *s = v.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
                meter.clipped |= i32::from(*s) != v;
            }
        }
        meter.output = output.iter().map(|n| n.unsigned_abs()).max().unwrap_or(0);
        meter.duck_rms = self.duck.rms();
        let [media, desktop] = self.duck.reductions();
        if music_gain > 0 {
            meter.reduction_percent = media;
        }
        if system_gain > 0 {
            meter.system_reduction_percent = desktop;
        }
        (output, meter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_levels_roundtrip_when_new_controls_are_unused() {
        let old = serde_json::json!({
            "programme":{"percent":90,"muted":false},
            "microphone":{"percent":50,"muted":true},
            "system":{"percent":0,"muted":false},
            "mute_all":false
        });
        let mut l: Levels = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(l.presenter.gain(), 100);
        assert!(!l.duck_background);
        assert_eq!(old, serde_json::to_value(l).unwrap());
        l.presenter.percent = 151;
        assert!(!l.valid());
    }

    #[test]
    fn separate_faders_sum_widely_before_clipping() {
        let mut levels = Levels::default();
        levels.programme.percent = 50;
        levels.presenter.percent = 25;
        let mut scene = SceneMix::default();
        let (pcm, meter) = scene.render(levels, &[30000], &[32000], &[3000], &[-1000]);
        assert_eq!(pcm, [25000]);
        assert_eq!(meter.presenter, 32000);
        assert!(!meter.clipped);
        levels.presenter.muted = true;
        assert_eq!(
            scene
                .render(levels, &[30000], &[32000], &[3000], &[-1000])
                .0,
            [17000]
        );
        levels.presenter.muted = false;
        levels.programme.muted = true;
        assert_eq!(
            scene
                .render(levels, &[30000], &[32000], &[3000], &[-1000])
                .0,
            [10000]
        );
    }

    #[test]
    fn only_audible_mic_or_presenter_duck_the_bed_and_volume_recovers_smoothly() {
        let mut levels = Levels {
            duck_background: true,
            ..Default::default()
        };
        for (voice, mic) in [(2000, 0), (0, 2000)] {
            let mut scene = SceneMix::default();
            let mut run =
                |l, v, m| scene.render(l, &[12000; 480], &[v; 480], &[m; 480], &[5000; 480]);
            assert_eq!(run(levels, 0, 0).0, [17000; 480]);
            assert_eq!(run(levels, 200, 200).0, [17400; 480]);
            let mut last = 19000;
            for _ in 0..5 {
                let (pcm, _) = run(levels, voice, mic);
                for sample in pcm {
                    assert!((0..=5).contains(&(last - sample)));
                    last = sample;
                }
            }
            assert_eq!(last, 10000);
            assert_eq!(run(levels, voice, mic).1.reduction_percent, 75);
            for _ in 0..23 {
                assert_eq!(run(levels, 0, 0).0, [8000; 480]);
            }
            last = 8000;
            for _ in 0..42 {
                for sample in run(levels, 0, 0).0 {
                    assert!((0..=1).contains(&(sample - last)));
                    last = sample;
                }
            }
            assert_eq!(last, 17000);
        }
        let mut scene = SceneMix::default();
        levels.microphone.muted = true;
        levels.presenter.muted = true;
        assert_eq!(
            scene
                .render(
                    levels,
                    &[1234; 4800],
                    &[32000; 4800],
                    &[32000; 4800],
                    &[5000; 4800]
                )
                .0,
            [6234; 4800]
        );
        levels.mute_all = true;
        assert_eq!(
            scene
                .render(levels, &[12000], &[32000], &[32000], &[5000])
                .0,
            [0]
        );
    }
    #[test]
    fn default_has_no_devices_and_clip_never_wraps() {
        let spec = Mix::default();
        assert!(spec.microphone.is_none() && spec.system.is_none());
        let (out, m) = combine(spec.levels, &[32767, -32768], &[100, -100], &[10, -10]);
        assert_eq!(out, [32767, -32768]);
        assert!(m.clipped);
        assert_eq!(m.output, 32768);
    }
    #[test]
    fn microphone_and_system_survive_a_role_interrupt_and_master_mute_is_final() {
        let mut levels = Levels::default();
        levels.microphone.percent = 50;
        levels.system.percent = 25;
        levels.programme.muted = true;
        let (out, m) = combine(levels, &[1234, 0], &[400, -400], &[1000, 1000]);
        assert_eq!(out, [450, 50]);
        assert_eq!(
            (m.programme, m.microphone, m.system, m.output),
            (1234, 400, 1000, 450)
        );
        levels.mute_all = true;
        let (out, m) = combine(levels, &[4000], &[200], &[112]);
        assert_eq!(out, [0]);
        assert_eq!(m.output, 0);
        assert!(!levels.programme_audible());
    }
}

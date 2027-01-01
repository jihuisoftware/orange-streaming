//! The output thread consumes every source once per 48 kHz programme block.
//! Endpoint handles are dropped when the programme stops, even on encoder failure.
mod clock;
mod loudness;
mod memory;
mod mutes;
#[cfg(any(windows, unix))]
pub(crate) use mutes::probe::diagnose_microphone;
mod silence;
mod switching;
mod team;
use orange_capture::audio::{Kind, Track};
use orange_program::mix::{
    InputBlock, Levels, MediaBuses, Meter, Mix, Outputs, Router, media_fade,
};
use serde_json::{Value, json};
use std::sync::Mutex;
pub(crate) use switching::Port;

struct State {
    version: u64,
    applied: Option<(u64, u64)>,
    levels: Levels,
    disconnect: bool,
    inputs: switching::Inputs,
    mutes: mutes::State,
    memory: orange_program::mix::memory::Status,
    recall_fade: Option<memory::RecallFade>,
    peaks: Meter,
    recording: Meter,
    monitor: Meter,
    mic: Value,
    system: Value,
}
struct Block {
    version: u64,
    raw: Levels,
    disconnect: bool,
    fade: Option<memory::RecallFade>,
}

impl State {
    fn latch(&self) -> Block {
        Block {
            version: self.version,
            raw: self.levels,
            disconnect: self.disconnect,
            fade: self.recall_fade,
        }
    }
}

pub struct Mixer {
    state: Mutex<State>,
    media_fade: Mutex<team::Fades>,
    watch: Mutex<silence::Watch>,
    scope: Option<orange_capture::Scope>,
    history: Option<orange_sessions::Reporter>,
}
type Input = Option<Result<Track, &'static str>>;
pub struct Sources<'a> {
    mixer: &'a Mixer,
    mic: Input,
    system: Input,
    mic_clock: clock::Log,
    system_clock: clock::Log,
    last: Levels,
    frame: Option<Block>,
    input_gate: Option<u64>,
    router: Router,
    loudness: loudness::Log,
}
impl Mixer {
    pub fn new(config: Option<&Mix>) -> Self {
        Self {
            media_fade: Default::default(),
            watch: Default::default(),
            state: Mutex::new(State {
                version: 0,
                applied: None,
                levels: config.map(|m| m.levels).unwrap_or_default(),
                disconnect: false,
                inputs: switching::Inputs::new(config),
                mutes: Default::default(),
                memory: Default::default(),
                recall_fade: None,
                peaks: Meter::default(),
                recording: Meter::default(),
                monitor: Meter::default(),
                mic: Value::Null,
                system: Value::Null,
            }),
            scope: None,
            history: None,
        }
    }
    pub fn with_history(mut self, history: Option<orange_sessions::Reporter>) -> Self {
        self.history = history;
        self
    }
    pub fn in_scope(mut self, token: Option<&str>) -> Self {
        #[cfg(any(windows, unix))]
        {
            self.scope = token.map(|t| {
                orange_capture::Scope::new(t, std::env::current_exe().unwrap_or_default())
            });
        }
        self
    }
    pub fn open(&self, config: Option<&Mix>) -> Sources<'_> {
        let mic = config
            .and_then(|m| m.microphone.clone())
            .map(|id| Track::start_in(Kind::Microphone, id, self.scope.as_ref()));
        let system = config
            .and_then(|m| m.system.clone())
            .map(|id| Track::start_in(Kind::System, id, self.scope.as_ref()));
        Sources {
            mixer: self,
            mic_clock: clock::Log::new(self.history.clone(), "microphone"),
            system_clock: clock::Log::new(self.history.clone(), "system"),
            mic,
            system,
            last: self.state.lock().unwrap().levels,
            frame: None,
            input_gate: None,
            router: Router::default(),
            loudness: loudness::Log::new(self.history.clone()),
        }
    }
    pub fn set(&self, expected: u64, levels: Levels) -> Result<u64, &'static str> {
        if !levels.valid() {
            return Err("invalid levels");
        }
        let mut s = self.state.lock().unwrap();
        if s.version != expected {
            if expected.checked_add(1) == Some(s.version) && s.levels == levels {
                return Ok(s.version);
            }
            return Err("mix changed");
        }
        s.version += 1;
        s.recall_fade = None;
        s.inputs.cancel();
        s.levels = levels;
        Ok(s.version)
    }
    pub fn request_fade(&self, edit: media_fade::Edit, gate: u64) -> Result<u64, &'static str> {
        self.media_fade
            .lock()
            .unwrap()
            .controller
            .request(edit, gate)
    }
    pub fn fade_status(&self) -> media_fade::Status {
        self.media_fade.lock().unwrap().controller.snapshot()
    }
    pub fn fade_media<const N: usize>(
        &self,
        sample: u64,
        gate: Option<u64>,
        buses: &mut MediaBuses<N>,
        cue: Option<media_fade::Scheduled>,
    ) {
        let (block, events) = self
            .media_fade
            .lock()
            .unwrap()
            .advance::<N>(sample, gate, cue);
        block.apply(buses);
        if let Some(history) = &self.history {
            for event in events.into_iter().flatten() {
                history.observe(&json!({"media_fade_event":event}));
            }
        }
    }
    pub fn disconnect(&self) -> u64 {
        let mut s = self.state.lock().unwrap();
        if !s.disconnect {
            s.inputs.cancel();
            s.inputs.last = Value::Null;
            s.disconnect = true;
            s.recall_fade = None;
            s.version += 1;
        }
        s.version
    }
    pub(crate) fn presenter_delay_ms(&self) -> u16 {
        self.state.lock().unwrap().levels.effects.presenter_ms
    }
    pub fn snapshot(&self) -> Value {
        let watch = self.silence_status();
        let s = self.state.lock().unwrap();
        json!({"version":s.version,"question_input":s.mutes.question(),"input_mute":s.mutes.controller.status(),
            "microphone_timer":{"version":1,"remaining_ms":s.mutes.controller.remaining_ms(std::time::Instant::now())},"custom_ducking":true,"speech_compression":1,"speech_eq":1,"levels":s.levels,"input_change":s.inputs.last,"monitor_attached":s.inputs.monitored(),"meter":s.peaks,"microphone":s.mic,"system":s.system,
            "outputs":{"stream":s.peaks,"recording":s.recording,"monitor":s.monitor},
            "silence_watch":watch,
            "memory":s.memory_status(),"memory_fade_version":1,
            "memory_fade":s.recall_fade.map(|f|f.status(s.mutes.controller.status().through_48k)),
            "applied_version":s.applied.map(|a|a.0),"applied_sample":s.applied.map(|a|a.1)})
    }
}
fn status(track: &Input, sample: u64, log: &mut clock::Log) -> Value {
    match track {
        Some(Ok(input)) => {
            let h = input.health();
            log.observe(sample, &h);
            json!({"state":h.state,"active":h.active,"instance":h.instance,"dropped":h.dropped,"gaps":h.gaps,"reconnects":h.reconnects,"signal_breaks":h.signal_breaks,
                "split_packets":h.split_packets,"prefix_samples":h.prefix_samples,
                "space_waits":h.space_waits,"space_timeouts":h.space_timeouts,
                "max_space_wait_us":h.max_space_wait_us,"timeout_dropped":h.timeout_dropped,"recovery_dropped":h.recovery_dropped,
                "buffered_ms":h.buffered_ms,"correction_ppm":h.correction_ppm,"adjusted_samples":h.adjusted_samples})
        }
        Some(Err(message)) => json!({"state":message}),
        None => Value::Null,
    }
}
fn read<const N: usize>(input: &Input, flush: bool) -> InputBlock<N> {
    if let Some(Ok(t)) = input {
        if flush {
            t.clear();
        }
        t.read_block()
    } else {
        InputBlock::default()
    }
}
impl Sources<'_> {
    /// Latch settings before decoding the programme so timing and gain
    /// always use the same revision for an entire block.
    pub fn begin(&mut self) -> Levels {
        let s = self.mixer.state.lock().unwrap();
        self.input_gate = None;
        self.frame = Some(s.latch());
        s.levels
    }
    pub fn silence(&mut self) {
        self.frame
            .as_mut()
            .expect("latch levels before applying standby")
            .raw
            .mute_all = true;
    }
    pub fn mix<const N: usize>(&mut self, sample: u64, source: &[i16; N]) -> Outputs<N> {
        self.render_mode(sample, &[[0; N]; 3], Some(source), true)
    }
    pub fn mix_scene<const N: usize>(
        &mut self,
        sample: u64,
        media: &orange_program::mix::MediaBuses<N>,
        presenter: &[i16; N],
    ) -> Outputs<N> {
        self.render(sample, media, Some(presenter))
    }
    pub fn render<const N: usize>(
        &mut self,
        sample: u64,
        source: &orange_program::mix::MediaBuses<N>,
        presenter: Option<&[i16; N]>,
    ) -> Outputs<N> {
        self.render_mode(sample, source, presenter, false)
    }
    fn render_mode<const N: usize>(
        &mut self,
        sample: u64,
        source: &orange_program::mix::MediaBuses<N>,
        presenter: Option<&[i16; N]>,
        full_screen: bool,
    ) -> Outputs<N> {
        if self.frame.is_none() {
            self.begin();
        }
        let Block {
            version,
            raw,
            disconnect,
            fade,
        } = self.frame.take().unwrap();
        let (levels, timed) = self.lock_inputs::<N>(sample, version, raw);
        if disconnect {
            self.mic = None;
            self.system = None;
            self.mic_clock.finish();
            self.system_clock.finish();
        }
        let resume = self.last.mute_all && !levels.mute_all;
        let replacement = self.apply_input::<N>(version, sample, resume);
        let read_mic = || {
            read(
                &self.mic,
                resume || (self.last.microphone.gain() == 0 && levels.microphone.gain() > 0),
            )
        };
        let read_system = || {
            read(
                &self.system,
                resume || (self.last.system.gain() == 0 && levels.system.gain() > 0),
            )
        };
        let (mic, system) = match replacement {
            Some((Port::Microphone, block)) => (block, read_system()),
            Some((Port::System, block)) => (read_mic(), block),
            None => (read_mic(), read_system()),
        };
        // Full-screen presenters use the original programme fader and sends.
        // Route their samples through the speech processor without changing
        // the saved matrix, input gates, reported meters or legacy ducking.
        let levels = timed.map_or(levels, |expected| {
            self.recheck_mic(sample, expected, levels)
        });
        let effective = |mut l: Levels| {
            if full_screen {
                l.duck_background = false;
                l.presenter = l.programme;
                let r = &mut l.routes;
                for c in [&mut r.stream, &mut r.recording, &mut r.monitor] {
                    c.presenter = c.programme;
                }
            }
            l
        };
        let ramp = fade.map(|f| orange_program::mix::memory::Fade {
            from: effective(f.from),
            duration_ms: f.duration_ms,
            elapsed_48k: f.elapsed(sample),
        });
        let mut out =
            self.router
                .mix_fading(effective(levels), source, presenter, &mic, &system, ramp);
        if full_screen {
            for bus in [&mut out.stream, &mut out.recording, &mut out.monitor] {
                bus.meter.programme = std::mem::take(&mut bus.meter.presenter);
            }
        }
        self.loudness.observe(&out);
        self.last = levels;
        let mic_status = status(&self.mic, sample, &mut self.mic_clock);
        let system_status = status(&self.system, sample, &mut self.system_clock);
        let mut state = self.mixer.state.lock().unwrap();
        if disconnect {
            state.inputs.loopback = None;
            state.inputs.microphone = None;
        }
        if !state.inputs.busy() && state.applied.is_none_or(|a| a.0 != version) {
            state.applied = Some((version, sample));
        }
        if state.version == version
            && let Some(fade) = &mut state.recall_fade
        {
            fade.start.get_or_insert(sample);
            if fade.elapsed(sample.saturating_add(N as u64)) >= u64::from(fade.duration_ms) * 48 {
                state.recall_fade = None;
            }
        }
        state.peaks = out.stream.meter;
        state.recording = out.recording.meter;
        state.monitor = out.monitor.meter;
        state.check_memory_inputs(&mic_status, &system_status);
        state.mic = mic_status;
        state.system = system_status;
        let event = state.mutes.finish(sample.saturating_add(N as u64));
        drop(state);
        if let Some(event) = event
            && let Some(log) = &self.mixer.history
        {
            log.observe(&json!({"input_mute_event":event}));
        }
        out
    }
}

/// The isolated diagnostic runs the same programme mixer with a sample
/// counter in place of a microphone. No room, device, output or listener.
#[cfg(any(windows, unix))]
pub async fn diagnose(token: &str) -> std::io::Result<()> {
    use std::io;
    let scope = orange_capture::Scope::new(token, std::env::current_exe()?);
    let mut config = Mix::default();
    config.levels.routes.monitor.microphone = false;
    let mixer = Mixer::new(Some(&config));
    let mut sources = mixer.open(None);
    sources.mic = Some(Ok(Track::probe(&scope).map_err(io::Error::other)?));
    let mut last = None;
    let mut instance = None;
    let mut count = 0;
    let mut max_late_us = 0;
    let mut min_queued_ms = u64::MAX;
    let mut first_queued_ms = None;
    let mut max_queued_ms = 0;
    let mut last_read = None;
    let mut max_read_gap_us = 0;
    const N: usize = 1600;
    let mut clock = crate::native::programme_clock::<N>();
    for tick in 0..180u64 {
        let scheduled = clock.tick().await;
        max_late_us = max_late_us.max(scheduled.elapsed().as_micros());
        let now = std::time::Instant::now();
        if let Some(previous) = last_read.replace(now) {
            max_read_gap_us = max_read_gap_us.max(now.duration_since(previous).as_micros());
        }
        let out = sources.mix(tick * N as u64, &[0; N]);
        let s = mixer.snapshot();
        let input = &s["microphone"];
        if last.is_some() || out.stream.pcm[0] != 0 {
            let queued = input["buffered_ms"].as_u64().unwrap_or(0);
            first_queued_ms.get_or_insert(queued);
            min_queued_ms = min_queued_ms.min(queued);
            max_queued_ms = max_queued_ms.max(queued);
            let delivery_us = sources
                .mic
                .as_ref()
                .and_then(|t| t.as_ref().ok())
                .map(|t| t.delivery_gap().as_micros());
            let metrics = |verified| {
                json!({"verified_samples":verified,"gaps":input["gaps"],"dropped":input["dropped"],
                "split_packets":input["split_packets"],"prefix_samples":input["prefix_samples"],
                "space_waits":input["space_waits"],"space_timeouts":input["space_timeouts"],
                "max_space_wait_us":input["max_space_wait_us"],"timeout_dropped":input["timeout_dropped"],"recovery_dropped":input["recovery_dropped"],
                "min_queued_ms":min_queued_ms,"first_queued_ms":first_queued_ms,"max_queued_ms":max_queued_ms,
                "max_read_gap_us":max_read_gap_us,"max_late_us":max_late_us,"max_delivery_gap_us":delivery_us})
            };
            let id = input["instance"]
                .as_u64()
                .ok_or(io::ErrorKind::BrokenPipe)?;
            if instance.is_some_and(|old| old != id) {
                println!("{}", json!({"error":"instance","metrics":metrics(count)}));
                return Err(io::Error::other("音频采集实例改变"));
            }
            if input["gaps"] != 0
                || input["dropped"] != 0
                || out.stream.pcm != out.recording.pcm
                || out.monitor.pcm != [0; N]
            {
                println!("{}", json!({"error":"mix","metrics":metrics(count)}));
                return Err(io::Error::other("音频共享或路由不连续"));
            }
            if instance.is_none() {
                instance = Some(id);
                println!(
                    "{}",
                    json!({"instance":id,"ready":true,"metrics":metrics(count)})
                );
                io::Write::flush(&mut io::stdout())?;
            }
            for n in out.stream.pcm {
                if n <= 0 || last.is_some_and(|m: i16| n != m % 30000 + 1) {
                    println!("{}", json!({"error":"sample","metrics":metrics(count)}));
                    return Err(io::Error::other("节目采样点不连续"));
                }
                last = Some(n);
                count += 1;
            }
            if count >= 96000 {
                let switched = sources
                    .check_switch(&scope, tick, &mut clock)
                    .await
                    .inspect_err(|_| {
                        println!("{}", json!({"error":"switch","metrics":metrics(count)}));
                    })?;
                println!(
                    "{}",
                    json!({"samples":count,"metrics":metrics(count),"disconnected":true,"monitor_silent":true,
                   "switch_sample":switched,"cancelled":true,"stale_rejected":true})
                );
                return Ok(());
            }
        }
    }
    Err(io::ErrorKind::TimedOut.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::monitor_feed::SAMPLES;
    #[test]
    fn ducking_settings_validate_and_apply_only_at_a_block_boundary() {
        use orange_program::mix::{DuckTrigger, Ducking};
        let mixer = Mixer::new(None);
        let mut inputs = mixer.open(None);
        let mut l = Levels {
            duck_background: true,
            ducking: Ducking {
                floor_percent: 40,
                trigger: DuckTrigger::Presenter,
                attack_ms: 10,
                ..Default::default()
            },
            ..Default::default()
        };
        l.routes.recording.presenter = false;
        let bed = [[10000; SAMPLES]; 3];
        let voice = [2000; SAMPLES];
        inputs.begin();
        assert_eq!(mixer.set(0, l), Ok(1));
        assert_eq!(mixer.set(0, l), Ok(1));
        let initial = inputs.mix_scene(0, &bed, &voice);
        assert_eq!(initial.stream.pcm, [12000; SAMPLES]);
        assert_eq!(mixer.snapshot()["applied_version"], 0);
        let changed = inputs.mix_scene(1920, &bed, &voice);
        assert_eq!(changed.stream.pcm[SAMPLES - 1], 6000);
        assert_eq!(changed.recording.pcm, [10000; SAMPLES]);
        assert_eq!(mixer.snapshot()["custom_ducking"], true);
        assert_eq!(mixer.snapshot()["outputs"]["stream"]["duck_rms"], 2000);
        assert_eq!(mixer.snapshot()["outputs"]["recording"]["duck_rms"], 0);
        assert_eq!(mixer.snapshot()["applied_sample"], 1920);
        assert_eq!(
            mixer.snapshot()["outputs"]["stream"]["reduction_percent"],
            60
        );
        assert_eq!(
            mixer.snapshot()["outputs"]["recording"]["reduction_percent"],
            0
        );
        l.ducking.floor_percent = 15;
        assert!(mixer.set(0, l).is_err());
        l.ducking.attack_ms = 0;
        assert!(mixer.set(1, l).is_err());
        assert_eq!(mixer.snapshot()["version"], 1);
        assert_eq!(
            inputs.mix_scene(3840, &bed, &voice).stream.pcm,
            [6000; SAMPLES]
        );
    }

    #[test]
    fn media_fade_scales_only_the_scene_bed_before_the_existing_routes() {
        let mixer = Mixer::new(None);
        let mut s = mixer.open(None);
        let mut levels = Levels::default();
        levels.routes.recording.presenter = false;
        levels.routes.monitor.programme = false;
        levels.programme.percent = 50;
        mixer.set(0, levels).unwrap();
        let edit = media_fade::Edit {
            revision: 0,
            gate: 8,
            fade_ms: 0,
            targets: media_fade::Targets {
                stream: Some(0),
                recording: Some(25),
                monitor: Some(100),
            },
        };
        mixer.request_fade(edit, 8).unwrap();
        let mut bed = [[16000; SAMPLES]; 3];
        let role = [3000; SAMPLES];
        mixer.fade_media(1920, Some(8), &mut bed, None);
        let out = s.mix_scene(1920, &bed, &role);
        assert_eq!(out.stream.pcm, role);
        assert_eq!(out.recording.pcm, [2000; SAMPLES]);
        assert_eq!(out.monitor.pcm, role);
        assert!(out.stream.role_enabled && !out.recording.role_enabled);
        assert_eq!(mixer.snapshot()["version"], 1);
        levels.mute_all = true;
        mixer.set(1, levels).unwrap();
        let mut bed = [[16000; SAMPLES]; 3];
        mixer.fade_media(3840, Some(8), &mut bed, None);
        let out = s.mix_scene(3840, &bed, &role);
        for lane in [out.stream, out.recording, out.monitor] {
            assert_eq!(lane.pcm, [0; SAMPLES]);
        }
        assert_eq!(mixer.fade_status().lanes[1].target, media_fade::FULL / 4);
    }

    #[test]
    fn role_onset_uses_the_role_fader_even_when_the_media_fader_is_muted() {
        let mixer = Mixer::new(None);
        let mut inputs = mixer.open(None);
        let mut levels = Levels::default();
        levels.programme.muted = true;
        mixer.set(0, levels).unwrap();
        let media = [[15000; SAMPLES]; 3];
        let voice = [5000; SAMPLES];
        let first = inputs.mix_scene(0, &media, &voice);
        assert_eq!(first.stream.pcm, voice);
        assert!(first.stream.role_enabled);
        assert_eq!(mixer.snapshot()["meter"]["presenter"], 5000);
        levels.programme.muted = false;
        levels.presenter.muted = true;
        mixer.set(1, levels).unwrap();
        let second = inputs.mix_scene(1920, &media, &voice);
        assert_eq!(second.stream.pcm, [15000; SAMPLES]);
        assert!(!second.stream.role_enabled);
        levels.mute_all = true;
        mixer.set(2, levels).unwrap();
        let muted = inputs.mix_scene(3840, &media, &voice);
        assert_eq!(muted.stream.pcm, [0; SAMPLES]);
        assert!(!muted.stream.role_enabled);
    }
    #[test]
    fn full_screen_equalizer_uses_the_programme_sends_and_keeps_the_source_meter() {
        let mixer = Mixer::new(None);
        let mut inputs = mixer.open(None);
        let mut levels = Levels::default();
        levels.effects.presenter_eq = Some(orange_program::mix::SpeechEq {
            mid_db: 6,
            ..Default::default()
        });
        levels.presenter.muted = true;
        levels.programme.percent = 50;
        levels.routes.monitor.programme = false;
        levels.routes.recording.presenter = false;
        mixer.set(0, levels).unwrap();
        let voice: [i16; SAMPLES] = std::array::from_fn(|i| {
            ((std::f64::consts::TAU * i as f64 / 30.).sin() * 6000.).round() as i16
        });
        let out = inputs.mix(0, &voice);
        assert_eq!(out.stream.pcm, out.recording.pcm);
        assert_eq!(out.monitor.pcm, [0; SAMPLES]);
        assert!((5945..5960).contains(&out.stream.pcm[1507]));
        assert_eq!(out.stream.meter.programme, 5967);
        assert_eq!(out.stream.meter.presenter, 0);
    }

    #[test]
    fn full_screen_compression_keeps_the_programme_fader_and_send_matrix() {
        let mixer = Mixer::new(None);
        let mut inputs = mixer.open(None);
        let mut levels = Levels::default();
        levels.effects.presenter_compressor = Some(Default::default());
        levels.presenter.muted = true;
        levels.programme.percent = 50;
        levels.routes.recording.programme = false;
        levels.routes.monitor.presenter = false;
        mixer.set(0, levels).unwrap();
        let source = [20000; SAMPLES];
        let out = inputs.mix(0, &source);
        assert!(out.stream.role_enabled && !out.recording.role_enabled);
        assert_eq!(out.recording.pcm, [0; SAMPLES]);
        assert_eq!(out.recording.meter.presenter_compression_db10, 0);
        assert_eq!(out.stream.pcm, out.monitor.pcm);
        assert_eq!(out.stream.pcm[0], 10000);
        assert!(out.stream.pcm[SAMPLES - 1] < 4000);
        assert_eq!(out.stream.meter.programme, 20000);
        assert_eq!(out.stream.meter.presenter, 0);
        let status = mixer.snapshot();
        assert_eq!(status["levels"], serde_json::json!(levels));
        assert_eq!(status["speech_compression"], 1);
        assert_eq!(status["speech_eq"], 1);
        assert!(
            status["outputs"]["stream"]["presenter_compression_db10"]
                .as_u64()
                .unwrap()
                > 70
        );
        let mut bad = levels;
        bad.effects.presenter_compressor.as_mut().unwrap().ratio = 0;
        assert!(mixer.set(1, bad).is_err());
        assert_eq!(mixer.snapshot()["version"], 1);
    }

    #[test]
    fn live_controls_reject_stale_changes_and_never_require_devices() {
        let config = Mix::default();
        let mixer = Mixer::new(Some(&config));
        let mut tracks = mixer.open(Some(&config));
        let input = [22000; SAMPLES];
        let start = tracks.mix(0, &input);
        assert_eq!(start.stream.pcm, input);
        assert!(start.stream.role_enabled);
        let mut levels = Levels::default();
        levels.programme.percent = 50;
        assert_eq!(mixer.set(0, levels), Ok(1));
        assert_eq!(tracks.mix(1920, &input).stream.pcm, [11000; SAMPLES]);
        assert!(mixer.set(0, Levels::default()).is_err());
        assert_eq!(mixer.set(0, levels), Ok(1));
        levels.mute_all = true;
        mixer.set(1, levels).unwrap();
        let muted = tracks.mix(3840, &input);
        assert_eq!(muted.stream.pcm, [0; SAMPLES]);
        assert!(!muted.stream.role_enabled);
        assert_eq!(mixer.snapshot()["applied_sample"], 3840);
        assert_eq!(mixer.snapshot()["meter"]["output"], 0);
    }
    #[test]
    fn disconnect_is_idempotent_and_keeps_the_programme_running() {
        let mixer = Mixer::new(None);
        let mut inputs = mixer.open(None);
        inputs.mic = Some(Err("simulated unplug"));
        inputs.system = Some(Err("simulated unplug"));
        let input = [2000; SAMPLES];
        assert_eq!(inputs.mix(0, &input).stream.pcm, input);
        assert_eq!(mixer.snapshot()["system"]["state"], "simulated unplug");
        assert_eq!(mixer.disconnect(), 1);
        assert_eq!(mixer.disconnect(), 1);
        assert_eq!(inputs.mix(1920, &input).stream.pcm, input);
        assert!(
            mixer.snapshot()["microphone"].is_null() && mixer.monitor().unwrap().loopback.is_none()
        );
        assert!(
            mixer
                .set(
                    0,
                    Levels {
                        mute_all: true,
                        ..Default::default()
                    }
                )
                .is_err()
        );
    }
}

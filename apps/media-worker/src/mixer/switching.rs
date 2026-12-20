//! Live input edits are local to a single authenticated programme. Candidate
//! audio stays out of the mix until it has a complete fresh block.
use super::*;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Port {
    Microphone,
    System,
}
impl Port {
    fn kind(self) -> Kind {
        match self {
            Self::Microphone => Kind::Microphone,
            Self::System => Kind::System,
        }
    }
}
struct Pending {
    port: Port,
    replacement: Option<(String, Track)>,
    deadline: Instant,
}
#[derive(Default)]
pub(super) struct Inputs {
    pub loopback: Option<String>,
    pub microphone: Option<String>,
    pub last: Value,
    pending: Option<Pending>,
    monitors: usize,
}
impl Inputs {
    pub fn new(config: Option<&Mix>) -> Self {
        Self {
            loopback: config.and_then(|m| m.system.clone()),
            microphone: config.and_then(|m| m.microphone.clone()),
            ..Default::default()
        }
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn cancel(&mut self) {
        if let Some(edit) = self.pending.take() {
            self.last = json!({"input":edit.port,"state":"cancelled"});
        }
    }
    pub fn monitored(&self) -> bool {
        self.monitors > 0
    }
}

// Keep monitor validation and loopback selection under the same lock.
// An active monitor is tied to the endpoint in its original handshake.
pub(crate) struct Monitor<'a> {
    mixer: &'a Mixer,
    pub loopback: Option<String>,
}
impl Drop for Monitor<'_> {
    fn drop(&mut self) {
        self.mixer.state.lock().unwrap().inputs.monitors -= 1;
    }
}
impl Mixer {
    pub fn monitor(&self) -> Option<Monitor<'_>> {
        let mut state = self.state.lock().unwrap();
        let inputs = &mut state.inputs;
        if inputs
            .pending
            .as_ref()
            .is_some_and(|p| p.port == Port::System)
        {
            return None;
        }
        inputs.monitors += 1;
        Some(Monitor {
            mixer: self,
            loopback: inputs.loopback.clone(),
        })
    }
    pub fn switch_input(
        &self,
        expected: u64,
        port: Port,
        device: Option<String>,
    ) -> Result<u64, &'static str> {
        self.stage(expected, port, device, |kind, id| {
            Track::start_in(kind, id, self.scope.as_ref())
        })
    }
    #[cfg(all(test, windows))]
    pub(crate) fn test_probe(
        &self,
        version: u64,
        port: Port,
        scope: &orange_capture::Scope,
        expire: bool,
    ) -> u64 {
        let v = self
            .stage(
                version,
                port,
                Some(if expire {
                    "test-only-private-input-2".into()
                } else {
                    "test-only-private-input".into()
                }),
                |_, _| Track::probe(scope),
            )
            .unwrap();
        if expire {
            self.state
                .lock()
                .unwrap()
                .inputs
                .pending
                .as_mut()
                .unwrap()
                .deadline = Instant::now();
        }
        v
    }
    fn stage(
        &self,
        expected: u64,
        port: Port,
        device: Option<String>,
        open: impl FnOnce(Kind, String) -> Result<Track, &'static str>,
    ) -> Result<u64, &'static str> {
        let mut state = self.state.lock().unwrap();
        if state.version != expected
            || state.inputs.busy()
            || state.applied.map(|a| a.0) != Some(expected)
        {
            return Err("mix changed");
        }
        let replacement = if let Some(id) = device {
            if id.trim().is_empty() || id.len() > 512 || id.contains(char::is_control) {
                return Err("invalid audio input");
            }
            if port == Port::System && state.inputs.monitored() {
                return Err("monitor active");
            }
            let (current, live) = match port {
                Port::Microphone => (&state.inputs.microphone, &state.mic),
                Port::System => (&state.inputs.loopback, &state.system),
            };
            if current.as_ref() == Some(&id) && live["active"] == true {
                return Err("audio input already active");
            }
            // Starts an asynchronous subscription. No device I/O on the mixer thread.
            let track = open(port.kind(), id.clone()).map_err(|_| "audio input unavailable")?;
            Some((id, track))
        } else {
            None
        };
        state.version += 1;
        state.disconnect = false;
        state.inputs.pending = Some(Pending {
            port,
            replacement,
            deadline: Instant::now() + Duration::from_secs(8),
        });
        state.inputs.last = json!({"input":port,"state":"pending"});
        Ok(state.version)
    }
    pub fn cancel_input(&self, expected: u64) -> Result<u64, &'static str> {
        let mut state = self.state.lock().unwrap();
        if state.version != expected || !state.inputs.busy() {
            return Err("mix changed");
        }
        state.inputs.cancel();
        state.version += 1;
        Ok(state.version)
    }
}

impl Sources<'_> {
    pub(super) fn apply_input<const N: usize>(
        &mut self,
        version: u64,
        sample: u64,
        resume: bool,
    ) -> Option<(Port, InputBlock<N>)> {
        let mut state = self.mixer.state.lock().unwrap();
        if state.version != version {
            return None;
        }
        let edit = state.inputs.pending.as_ref()?;
        let port = edit.port;
        let result = if let Some((_, track)) = &edit.replacement {
            if Instant::now() >= edit.deadline {
                Err("timeout")
            } else {
                if resume {
                    track.clear();
                }
                match track.first_block::<N>() {
                    Ok(None) => return None,
                    Ok(Some(block)) => Ok((block, "connected")),
                    Err(_) => Err("unavailable"),
                }
            }
        } else {
            Ok((InputBlock::default(), "disconnected"))
        };
        let edit = state.inputs.pending.take()?;
        let (block, outcome) = match result {
            Err(reason) => (None, reason),
            Ok((block, outcome)) => {
                let (slot, log) = match port {
                    Port::Microphone => {
                        state.inputs.microphone =
                            edit.replacement.as_ref().map(|(id, _)| id.clone());
                        (&mut self.mic, &mut self.mic_clock)
                    }
                    Port::System => {
                        state.inputs.loopback = edit.replacement.as_ref().map(|(id, _)| id.clone());
                        (&mut self.system, &mut self.system_clock)
                    }
                };
                log.finish();
                *slot = edit.replacement.map(|(_, track)| Ok(track));
                (Some((port, block)), outcome)
            }
        };
        state.inputs.last = json!({"input":port,"state":outcome,"sample_48k":sample});
        if let Some(reporter) = &self.mixer.history {
            reporter.observe(&json!({"audio_input":state.inputs.last}));
        }
        block
    }
}

// Reuse the internal synthetic counter on the diagnostic path only. No
// management command can request a probe or override the device opener.
#[cfg(any(windows, unix))]
impl Sources<'_> {
    pub(super) fn check_switch(
        &mut self,
        scope: &orange_capture::Scope,
        tick: u64,
    ) -> std::io::Result<u64> {
        use std::io;
        const N: usize = 1600;
        let mixer = self.mixer;
        let stage = |version, port| {
            mixer
                .stage(version, port, Some("probe".into()), |_, _| {
                    Track::probe(scope)
                })
                .map_err(io::Error::other)
        };
        let version = stage(0, Port::Microphone)?;
        let start = Instant::now();
        for i in 1..=60 {
            let now = tick + i;
            let sample = now * N as u64;
            let next = start + Duration::from_secs_f64(i as f64 / 30.);
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
            let block = self.mix(sample, &[0; N]);
            if block.stream.pcm.iter().any(|s| *s <= 0)
                || block
                    .stream
                    .pcm
                    .windows(2)
                    .any(|w| w[1] != w[0] % 30000 + 1)
                || block.stream.pcm != block.recording.pcm
                || block.monitor.pcm != [0; N]
            {
                return Err(io::Error::other("切换时出现缺块或音频路由异常"));
            }
            let snapshot = mixer.snapshot();
            if snapshot["input_change"]["state"] == "pending" {
                continue;
            }
            if snapshot["input_change"]["state"] != "connected"
                || snapshot["applied_sample"] != sample
                || snapshot["applied_version"] != version
                || snapshot.to_string().contains("probe")
            {
                return Err(io::Error::other("切换回执与当前音频块不符"));
            }
            let pending = stage(version, Port::System)?;
            let cancelled = mixer.cancel_input(pending).map_err(io::Error::other)?;
            if mixer.switch_input(version, Port::Microphone, None).is_ok() {
                return Err(io::Error::other("接受了过期的音频输入操作"));
            }
            self.mix((now + 1) * N as u64, &[0; N]);
            mixer
                .switch_input(cancelled, Port::Microphone, None)
                .map_err(io::Error::other)?;
            let detached = self.mix((now + 2) * N as u64, &[0; N]);
            if detached.stream.pcm != [0; N]
                || detached.recording.pcm != [0; N]
                || !mixer.snapshot()["system"].is_null()
                || !mixer.snapshot()["microphone"].is_null()
            {
                return Err(io::Error::other("取消或断开后仍有输入"));
            }
            return Ok(sample);
        }
        Err(io::Error::other("模拟输入切换超时"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monitor_ownership_is_atomic_with_the_system_input_change() {
        let cfg = Mix {
            system: Some("original-output".into()),
            ..Default::default()
        };
        let mixer = Mixer::new(Some(&cfg));
        let mut sources = mixer.open(None);
        sources.mix(0, &[0; 1920]);
        let first = mixer.monitor().unwrap();
        let second = mixer.monitor().unwrap();
        assert_eq!(first.loopback.as_deref(), Some("original-output"));
        drop(first);
        assert_eq!(
            mixer.stage(0, Port::System, Some("other".into()), |_, _| panic!()),
            Err("monitor active")
        );
        drop(second);
        assert_eq!(mixer.switch_input(0, Port::System, None), Ok(1));
        assert!(mixer.monitor().is_none());
        sources.mix(1920, &[0; 1920]);
        assert!(mixer.monitor().unwrap().loopback.is_none());
        assert_eq!(mixer.snapshot()["input_change"]["state"], "disconnected");
        assert_eq!(mixer.snapshot()["applied_sample"], 1920);
        assert!(!mixer.snapshot().to_string().contains("original-output"));
    }
    #[test]
    fn pending_edit_is_fenced_by_the_latched_block_and_emergency_stop() {
        let mixer = Mixer::new(None);
        let mut sources = mixer.open(None);
        sources.mic = Some(Err("existing"));
        sources.mix(0, &[0; 1600]);
        sources.begin();
        assert_eq!(mixer.switch_input(0, Port::Microphone, None), Ok(1));
        assert!(mixer.switch_input(1, Port::System, None).is_err());
        sources.mix(1600, &[0; 1600]);
        assert_eq!(mixer.snapshot()["applied_version"], 0);
        assert_eq!(mixer.snapshot()["microphone"]["state"], "existing");
        assert_eq!(mixer.cancel_input(1), Ok(2));
        sources.mix(3200, &[0; 1600]);
        assert_eq!(mixer.snapshot()["microphone"]["state"], "existing");
        assert_eq!(mixer.snapshot()["input_change"]["state"], "cancelled");
        assert!(
            mixer
                .stage(0, Port::Microphone, Some("stale".into()), |_, _| panic!())
                .is_err()
        );
        assert!(
            mixer
                .stage(2, Port::Microphone, Some("".into()), |_, _| panic!())
                .is_err()
        );
        assert!(
            mixer
                .stage(2, Port::Microphone, Some("missing".into()), |_, _| Err(
                    "private error"
                ))
                .is_err()
        );
        assert_eq!(mixer.snapshot()["version"], 2);
        assert_eq!(mixer.switch_input(2, Port::Microphone, None), Ok(3));
        let levels = Levels {
            mute_all: true,
            ..Levels::default()
        };
        assert_eq!(mixer.set(3, levels), Ok(4));
        sources.mix(4800, &[0; 1600]);
        assert_eq!(mixer.snapshot()["microphone"]["state"], "existing");
        assert_eq!(mixer.switch_input(4, Port::Microphone, None), Ok(5));
        assert_eq!(mixer.disconnect(), 6);
        sources.mix(6400, &[0; 1600]);
        assert!(mixer.snapshot()["microphone"].is_null());
        assert_eq!(mixer.snapshot()["applied_version"], 6);
    }
}

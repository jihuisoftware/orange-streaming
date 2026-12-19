//! System audio monitor for desktop rehearsal.
use crate::listening::{Prefs, device::Sink};
use orange_program::monitor_feed::{RATE, SAMPLES};
use orange_program::presenter::Voice;
#[cfg(test)]
use orange_voice::{Apartment, envelope, read_wave};
use std::error::Error;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const TICK: Duration = Duration::from_millis(15);

pub struct Speech {
    output: Arc<Mutex<Prefs>>,
    generation: Arc<AtomicU64>,
    commands: mpsc::Sender<(u64, String, Voice)>,
    results: mpsc::Receiver<(u64, Progress)>,
}

pub enum Progress {
    Playing { mouth: u8, sample_48k: u64 },
    Finished,
    Failed(String),
}

impl Speech {
    pub fn spawn() -> Self {
        Self::with_monitor_muted(false)
    }

    pub(super) fn with_monitor_muted(muted: bool) -> Self {
        let generation = Arc::new(AtomicU64::new(0));
        let current = Arc::clone(&generation);
        let output = Arc::new(Mutex::new(Prefs {
            muted,
            ..Prefs::default()
        }));
        let settings = output.clone();
        let (commands, incoming) = mpsc::channel::<(u64, String, Voice)>();
        let (outgoing, results) = mpsc::channel();
        std::thread::spawn(move || {
            for (id, text, voice) in incoming {
                let cancelled = || current.load(Ordering::Acquire) != id;
                if cancelled() {
                    continue;
                }
                let report = |event| {
                    let _ = outgoing.send((id, event));
                };
                let result = rehearse(&text, &voice, cancelled, report, &settings);
                if !cancelled() {
                    report(match result {
                        Ok(_) => Progress::Finished,
                        Err(e) => Progress::Failed(e.to_string()),
                    });
                }
            }
        });
        Self {
            output,
            generation,
            commands,
            results,
        }
    }

    #[cfg(test)]
    pub fn speak(&self, text: &str) -> Result<()> {
        self.speak_with(text, &Voice::default())
    }
    pub fn set_output(&self, prefs: &Prefs) {
        self.output.lock().unwrap().clone_from(prefs);
    }
    pub fn speak_with(&self, text: &str, voice: &Voice) -> Result<()> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > 2000 {
            return Err("请输入 1 至 2000 字的播报词".into());
        }
        let id = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.commands.send((id, text.to_owned(), voice.clone()))?;
        Ok(())
    }

    pub fn cancel(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    pub fn updates(&self) -> impl Iterator<Item = Progress> + '_ {
        let id = self.generation.load(Ordering::Acquire);
        self.results
            .try_iter()
            .filter_map(move |(sent, event)| (id == sent).then_some(event))
    }
}

impl Drop for Speech {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn rehearse(
    text: &str,
    voice: &Voice,
    cancelled: impl Fn() -> bool,
    report: impl Fn(Progress),
    settings: &Mutex<Prefs>,
) -> Result<()> {
    let Some(pcm) = orange_voice::programme_pcm_with(text, voice, &cancelled)? else {
        return Ok(());
    };
    if pcm.is_empty() || cancelled() {
        return Ok(());
    }
    let mut device = settings.lock().unwrap().device.clone();
    let mut sink = Sink::open(&device)?;
    let mut submitted = 0usize;
    let mut played = 0usize;
    let mut advanced = Instant::now();
    let mut check = Instant::now();
    let mut levels = Vec::new();
    let mut previous = 0.;
    for samples in pcm.chunks(RATE as usize / 50) {
        let power = samples
            .iter()
            .map(|s| (f64::from(*s) / 32768.).powi(2))
            .sum::<f64>();
        previous = 0.25 * previous + 0.75 * orange_voice::mouth_level(power, samples.len());
        levels.push(previous.round() as u8);
    }
    while !cancelled() {
        let prefs = settings.lock().unwrap().clone();
        let default_changed = if device.is_empty() && check.elapsed() > Duration::from_secs(1) {
            check = Instant::now();
            !sink.still_default()?
        } else {
            false
        };
        if prefs.device != device || default_changed {
            drop(sink);
            device = prefs.device.clone();
            sink = Sink::open(&device)?;
            submitted = played;
            advanced = Instant::now();
        }
        if submitted < pcm.len() && sink.free_frames()? >= SAMPLES {
            let count = (pcm.len() - submitted).min(SAMPLES);
            let mut block = [0; SAMPLES];
            block[..count].copy_from_slice(&pcm[submitted..submitted + count]);
            sink.write(submitted as u64, &block, prefs.gain())?;
            submitted += count;
            if submitted == pcm.len() {
                sink.start()?;
            }
        }
        if let Some(sample) = sink.playing_sample()? {
            let sample = (sample as usize).min(pcm.len());
            if sample == pcm.len() {
                break;
            }
            if sample > played {
                played = sample;
                advanced = Instant::now();
            }
            report(Progress::Playing {
                sample_48k: sample as u64,
                mouth: levels[sample / (RATE as usize / 50)],
            });
        }
        if advanced.elapsed() > Duration::from_secs(5) {
            return Err("监听设备未推进播放时钟".into());
        }
        std::thread::sleep(TICK);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    #[ignore = "requires a Windows Mandarin voice and a working playback device"]
    fn system_playback_advances_mouth_and_accepts_interrupt() {
        let heard = Cell::new(false);
        let cancel_at = Cell::new(None);
        rehearse(
            "这是一段较长的直播开场白，用来测试在播放中途停止语音。",
            &Voice::default(),
            || cancel_at.get().is_some(),
            |progress| {
                if matches!(progress, Progress::Playing { mouth,.. } if mouth > 10) {
                    heard.set(true);
                    cancel_at.set(Some(Instant::now()));
                }
            },
            &Mutex::new(Prefs {
                muted: true,
                ..Default::default()
            }),
        )
        .unwrap();
        assert!(heard.get(), "playback clock never reached voiced samples");
        let stopped_in = cancel_at.get().unwrap().elapsed();
        assert!(
            stopped_in < Duration::from_millis(250),
            "stop took {stopped_in:?}"
        );
        eprintln!("Muted device playback reached voiced PCM; closed in {stopped_in:?}");
    }

    #[test]
    #[ignore = "requires an installed Windows Mandarin voice"]
    fn local_mandarin_produces_pcm_and_articulation() {
        let _apt = Apartment::enter().unwrap();
        let stream = orange_voice::synthesize("欢迎来到橘子直播间。", &|| false)
            .unwrap()
            .unwrap();
        let wave = read_wave(&stream).unwrap();
        let levels = envelope(&wave).unwrap();
        assert!(levels.iter().any(|v| *v > 10));
        assert!(levels.iter().any(|v| *v < 5));
        eprintln!(
            "Synthesized {} bytes, {} envelope windows",
            wave.len(),
            levels.len()
        );
    }
}

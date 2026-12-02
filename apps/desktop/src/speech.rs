//! System audio monitor for desktop rehearsal.
use orange_program::presenter::Voice;
use orange_voice::{Apartment, WINDOW_MS, envelope, read_wave, synthesize_with};
use std::error::Error;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use windows::Foundation::TypedEventHandler;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::MediaPlayer;
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const TICK: Duration = Duration::from_millis(15);

pub struct Speech {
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
                let result = rehearse(&text, &voice, cancelled, report, muted);
                if !cancelled() {
                    report(match result {
                        Ok(_) => Progress::Finished,
                        Err(e) => Progress::Failed(e.to_string()),
                    });
                }
            }
        });
        Self {
            generation,
            commands,
            results,
        }
    }

    #[cfg(test)]
    pub fn speak(&self, text: &str) -> Result<()> {
        self.speak_with(text, &Voice::default())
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

struct Player(MediaPlayer);
impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.Pause();
        let _ = self.0.Close();
    }
}

fn rehearse(
    text: &str,
    voice: &Voice,
    cancelled: impl Fn() -> bool,
    report: impl Fn(Progress),
    muted: bool,
) -> Result<()> {
    let _apartment = Apartment::enter()?;
    let Some(stream) = synthesize_with(text, voice, &cancelled)? else {
        return Ok(());
    };
    let levels = envelope(&read_wave(&stream)?)?;
    if cancelled() {
        return Ok(());
    }
    stream.Seek(0)?;
    let source = MediaSource::CreateFromStream(&stream, &stream.ContentType()?)?;
    let player = Player(MediaPlayer::new()?);
    player.0.SetAutoPlay(false)?;
    player.0.SetIsMuted(muted)?;
    let (tx, rx) = mpsc::channel::<bool>();
    let ended = tx.clone();
    player.0.MediaEnded(&TypedEventHandler::new(move |_, _| {
        let _ = ended.send(true);
        Ok(())
    }))?;
    player.0.MediaFailed(&TypedEventHandler::new(move |_, _| {
        let _ = tx.send(false);
        Ok(())
    }))?;
    player.0.SetSource(&source)?;
    let session = player.0.PlaybackSession()?;
    if cancelled() {
        return Ok(());
    }
    player.0.Play()?;
    let mut last_position = 0;
    let mut last_advance = Instant::now();
    while !cancelled() {
        match rx.recv_timeout(TICK) {
            Ok(true) => break,
            Ok(false) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("节目监听播放失败，请检查 Windows 音频输出设备".into());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let position = session.Position()?.Duration.max(0);
        if position > last_position {
            last_position = position;
            last_advance = Instant::now();
        } else if last_advance.elapsed() > Duration::from_secs(10) {
            return Err("监听设备未推进播放时钟，请检查音频输出".into());
        }
        let frame = position as usize / (10_000 * WINDOW_MS);
        report(Progress::Playing {
            sample_48k: position as u64 * 48 / 10_000,
            mouth: levels.get(frame).copied().unwrap_or(0),
        });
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
            true,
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

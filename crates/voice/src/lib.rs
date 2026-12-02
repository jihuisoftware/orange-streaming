//! Offline Mandarin speech using installed Windows voices. All WinRT objects stay on the worker.
pub mod recognition;
use std::error::Error;
use std::io::Cursor;
use std::time::{Duration, Instant};
use windows::Media::SpeechSynthesis::{SpeechSynthesisStream, SpeechSynthesizer};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::HSTRING;
use windows_future::AsyncStatus;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const TICK: Duration = Duration::from_millis(15);
pub const WINDOW_MS: usize = 20;

pub struct Apartment(std::marker::PhantomData<std::rc::Rc<()>>);

impl Apartment {
    pub fn enter() -> Result<Self> {
        // Each call is balanced on this same dedicated thread.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self(std::marker::PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

pub fn synthesize(
    text: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<SpeechSynthesisStream>> {
    let synth = SpeechSynthesizer::new()?;
    let voices = SpeechSynthesizer::AllVoices()?;
    let voice = (0..voices.Size()?)
        .filter_map(|i| voices.GetAt(i).ok())
        .find(|voice| {
            voice.Language().is_ok_and(|lang| {
                let tag = lang.to_string().to_ascii_lowercase();
                tag == "zh-cn" || tag.starts_with("zh-hans")
            })
        })
        .ok_or("未找到简体中文语音，请在 Windows 语言设置中安装中文语音包")?;
    synth.SetVoice(&voice)?;
    let job = synth.SynthesizeTextToStreamAsync(&HSTRING::from(text))?;
    let deadline = Instant::now() + Duration::from_secs(60);
    while job.Status()? == AsyncStatus::Started {
        if cancelled() {
            job.Cancel()?;
            return Ok(None);
        }
        if Instant::now() > deadline {
            job.Cancel()?;
            return Err("语音合成超时".into());
        }
        std::thread::sleep(TICK);
    }
    Ok(Some(job.GetResults()?))
}

// One RMS measurement per 20 ms of interleaved PCM; clip quiet room noise and smooth transitions.
pub fn envelope(wave: &[u8]) -> Result<Vec<u8>> {
    let mut reader = hound::WavReader::new(Cursor::new(wave))?;
    let spec = reader.spec();
    if spec.bits_per_sample != 16 || spec.sample_format != hound::SampleFormat::Int {
        return Err("不支持的合成语音格式，预期 16 位 PCM".into());
    }
    let window = (spec.sample_rate as usize * WINDOW_MS / 1000).max(1) * spec.channels as usize;
    let mut levels = Vec::new();
    let (mut power, mut count, mut previous) = (0_f64, 0_usize, 0_f64);
    for sample in reader.samples::<i16>() {
        power += (f64::from(sample?) / 32768.0).powi(2);
        count += 1;
        if count == window {
            let level = (((power / count as f64).sqrt() - 0.006) * 650.0).clamp(0.0, 100.0);
            previous = 0.25 * previous + 0.75 * level;
            levels.push(previous.round() as u8);
            power = 0.0;
            count = 0;
        }
    }
    if count > 0 {
        levels.push((((power / count as f64).sqrt() - 0.006) * 650.0).clamp(0.0, 100.0) as u8);
    }
    Ok(levels)
}

pub fn read_wave(stream: &SpeechSynthesisStream) -> Result<Vec<u8>> {
    let size = stream.Size()?;
    if size == 0 || size > 64 * 1024 * 1024 {
        return Err("合成音频长度异常".into());
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let len = reader.LoadAsync(size as u32)?.join()?;
    if u64::from(len) != size {
        return Err("合成音频不完整".into());
    }
    let mut bytes = vec![0; len as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

/// Convert the selected Windows voice into one 48 kHz track for both animation and encoding.
pub fn programme_pcm(text: &str, cancelled: &impl Fn() -> bool) -> Result<Option<Vec<i16>>> {
    let _apartment = Apartment::enter()?;
    let Some(stream) = synthesize(text, cancelled)? else {
        return Ok(None);
    };
    let bytes = read_wave(&stream)?;
    if cancelled() {
        return Ok(None);
    }
    let mut reader = hound::WavReader::new(Cursor::new(bytes))?;
    let format = reader.spec();
    if format.sample_format != hound::SampleFormat::Int
        || format.bits_per_sample != 16
        || !(8000..=96000).contains(&format.sample_rate)
        || !(1..=2).contains(&format.channels)
    {
        return Err("不支持的 Windows 语音 PCM 格式".into());
    }
    let samples: Vec<_> = reader
        .samples::<i16>()
        .collect::<std::result::Result<_, _>>()?;
    let mono: Vec<i16> = samples
        .chunks_exact(format.channels as usize)
        .map(|s| (s.iter().map(|&v| i32::from(v)).sum::<i32>() / i32::from(format.channels)) as i16)
        .collect();
    if mono.is_empty() {
        return Err("语音合成返回了空音轨".into());
    }
    let len = (mono.len() as u64 * 48000).div_ceil(u64::from(format.sample_rate));
    if len > 48000 * 600 {
        return Err("单段播报超过十分钟".into());
    }
    let mut result = Vec::with_capacity(len as usize);
    for i in 0..len {
        let pos = i * u64::from(format.sample_rate);
        let idx = (pos / 48000) as usize;
        let frac = (pos % 48000) as i64;
        let a = i64::from(mono[idx]);
        let b = i64::from(mono[(idx + 1).min(mono.len() - 1)]);
        result.push(((a * (48000 - frac) + b * frac) / 48000) as i16);
    }
    Ok(Some(result))
}

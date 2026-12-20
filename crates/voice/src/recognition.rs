//! Local, finite audio dictation. The recognizer only receives the supplied in-memory PCM.
use crate::Apartment;
use std::time::{Duration, Instant};
use windows::Win32::Media::{Audio::WAVEFORMATEX, Speech::*};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{GUID, IUnknown, Interface, PCWSTR, PWSTR, w};

pub const RATE: u32 = 16_000;
pub const MAX_SECONDS: u32 = 30;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

// SPDFID_WaveFormatEx, the SAPI format identifier for the supplied WAVEFORMATEX.
const WAVE_FORMAT: GUID = GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);

/// Downmixing happens in the capture callback. Use a box filter for downsampling and
/// linear interpolation for lower-rate devices, retaining sample duration.
pub fn resample(samples: &[f32], rate: u32) -> Result<Vec<i16>> {
    if !(8_000..=192_000).contains(&rate) || samples.len() > rate as usize * MAX_SECONDS as usize {
        return Err("录音采样率或长度超出范围".into());
    }
    let scale = u64::from(RATE);
    let n = (samples.len() as u64 * scale / u64::from(rate)) as usize;
    let sample = |i: usize| samples[i.min(samples.len() - 1)].clamp(-1., 1.);
    let mut out = Vec::with_capacity(n);
    for j in 0..n {
        let start = j as u64 * u64::from(rate);
        let end = start + u64::from(rate);
        let i = (start / scale) as usize;
        let value = if rate >= RATE {
            let mut total = 0.;
            let mut pos = start;
            while pos < end {
                let k = pos / scale;
                let next = ((k + 1) * scale).min(end);
                total += sample(k as usize) * (next - pos) as f32;
                pos = next;
            }
            total / rate as f32
        } else {
            let fraction = (start % scale) as f32 / RATE as f32;
            sample(i) * (1. - fraction) + sample(i + 1) * fraction
        };
        out.push((value * 32767.).round() as i16);
    }
    Ok(out)
}

struct Event(SPEVENT);
impl Event {
    fn id(&self) -> i32 {
        self.0._bitfield & 0xffff
    }
    fn result_text(&self) -> Result<String> {
        if self.0._bitfield >> 16 != SPET_LPARAM_IS_OBJECT.0 || self.0.lParam.0 == 0 {
            return Err("识别事件缺少结果".into());
        }
        unsafe {
            // The event owns the original IUnknown. QueryInterface obtains our own result reference.
            let raw = self.0.lParam.0 as *mut std::ffi::c_void;
            let object = IUnknown::from_raw_borrowed(&raw).ok_or("识别结果为空")?;
            let result: ISpRecoResult = object.cast()?;
            let mut text = PWSTR::null();
            result.GetText(u32::MAX, u32::MAX, true, &mut text, None)?;
            if text.is_null() {
                return Ok(String::new());
            }
            let decoded = text.to_string();
            CoTaskMemFree(Some(text.0.cast()));
            Ok(decoded?)
        }
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        let ptr = self.0.lParam.0 as *mut std::ffi::c_void;
        if ptr.is_null() {
            return;
        }
        // Mirrors SpClearEvent from the Windows SDK, including unconsumed recognition results.
        unsafe {
            match self.0._bitfield >> 16 {
                k if k == SPET_LPARAM_IS_OBJECT.0 || k == SPET_LPARAM_IS_TOKEN.0 => {
                    drop(IUnknown::from_raw(ptr))
                }
                k if k == SPET_LPARAM_IS_POINTER.0 || k == SPET_LPARAM_IS_STRING.0 => {
                    CoTaskMemFree(Some(ptr))
                }
                _ => (),
            }
        }
    }
}

/// One gesture, one apartment and one recognizer. The inactive grammar
/// can load while the separate capture worker collects a finite utterance.
/// The recognizer is never pointed at an audio device.
pub struct Prepared {
    grammar: ISpRecoGrammar,
    context: ISpRecoContext,
    recognizer: ISpRecognizer,
    _apartment: Apartment,
}

fn stream(data: &[u8]) -> Result<ISpStream> {
    unsafe {
        let audio: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_INPROC_SERVER)?;
        let memory = SHCreateMemStream(Some(data)).ok_or("无法建立内存音频流")?;
        let format = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        audio.SetBaseStream(&memory, &WAVE_FORMAT, &format)?;
        Ok(audio)
    }
}
impl Prepared {
    fn load(data: &[u8]) -> Result<Self> {
        let _apartment = Apartment::enter().map_err(|e| e.to_string())?;
        unsafe {
            let category: ISpObjectTokenCategory =
                CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_INPROC_SERVER)?;
            category.SetId(SPCAT_RECOGNIZERS, false)?;
            let tokens = category.EnumTokens(w!("Language=804"), PCWSTR::null())?;
            let mut token = None;
            let mut fetched = 0;
            tokens.Next(1, &mut token, Some(&mut fetched))?;
            let token = token
                .ok_or("未找到简体中文离线识别引擎，请在 Windows 语言设置中安装中文语音识别")?;
            let recognizer: ISpRecognizer =
                CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_INPROC_SERVER)?;
            recognizer.SetRecognizer(&token)?;
            let audio = stream(data)?;
            recognizer.SetInput(&audio, true)?;
            let ctx = recognizer.CreateRecoContext()?;
            ctx.SetNotifyWin32Event()?;
            let mask = [
                SPEI_RESERVED1,
                SPEI_RESERVED2,
                SPEI_RECOGNITION,
                SPEI_END_SR_STREAM,
            ]
            .into_iter()
            .fold(0, |bits, event| bits | (1u64 << event.0));
            ctx.SetInterest(mask, mask)?;
            let grammar = ctx.CreateGrammar(1)?;
            grammar.LoadDictation(PCWSTR::null(), SPLO_STATIC)?;
            Ok(Self {
                grammar,
                context: ctx,
                recognizer,
                _apartment,
            })
        }
    }
    pub fn prepare() -> Result<Self> {
        // An inactive, memory-only input also fences engines which eagerly
        // look for an input while loading the dictation grammar.
        let ready = Self::load(&[0; 3200])?;
        unsafe {
            ready.recognizer.SetRecoState(SPRST_INACTIVE)?;
        }
        Ok(ready)
    }
}

pub fn transcribe(pcm: &[i16], cancelled: impl Fn() -> bool) -> Result<Option<String>> {
    transcribe_prepared(None, pcm, cancelled)
}
pub fn transcribe_prepared(
    ready: Option<Prepared>,
    pcm: &[i16],
    cancelled: impl Fn() -> bool,
) -> Result<Option<String>> {
    if cancelled() {
        return Ok(None);
    }
    if pcm.len() < RATE as usize / 5 || pcm.len() > RATE as usize * MAX_SECONDS as usize {
        return Err("请按住说话至少 0.2 秒，每次最多 30 秒".into());
    }
    if !pcm.iter().any(|v| v.unsigned_abs() > 120) {
        return Err("未检测到声音，请检查麦克风并重试".into());
    }
    let mut data = vec![0; RATE as usize / 5]; // 100 ms lead-in; PCM uses two bytes per sample.
    data.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
    data.resize(data.len() + RATE as usize * 2, 0);

    let worker = if let Some(ready) = ready {
        let input = stream(&data)?;
        if unsafe { ready.recognizer.SetInput(&input, true) }.is_ok() {
            ready
        } else {
            drop(ready);
            Prepared::load(&data)?
        }
    } else {
        Prepared::load(&data)?
    };
    if cancelled() {
        return Ok(None);
    }
    let (recognizer, ctx, grammar) = (&worker.recognizer, &worker.context, &worker.grammar);
    unsafe {
        grammar.SetDictationState(SPRS_ACTIVE)?;
        recognizer.SetRecoState(SPRST_ACTIVE)?;
        let deadline = Instant::now()
            + Duration::from_secs(12)
            + Duration::from_secs_f64(pcm.len() as f64 / f64::from(RATE));
        let mut transcript = String::new();
        loop {
            if cancelled() {
                recognizer.SetRecoState(SPRST_INACTIVE_WITH_PURGE)?;
                return Ok(None);
            }
            if Instant::now() > deadline {
                return Err("本机语音识别超时，请重试".into());
            }
            ctx.WaitForNotifyEvent(50)?;
            loop {
                let mut raw = SPEVENT::default();
                let mut count = 0;
                ctx.GetEvents(1, &mut raw, &mut count)?;
                if count == 0 {
                    break;
                }
                let event = Event(raw);
                if event.id() == SPEI_RECOGNITION.0 {
                    let text = event.result_text()?;
                    transcript.push_str(text.trim());
                } else if event.id() == SPEI_END_SR_STREAM.0 {
                    if transcript.trim().is_empty() {
                        return Err("没有听清这段话，请重新提问或打字".into());
                    }
                    return Ok(Some(transcript));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_conversion_preserves_duration_and_dc_level() {
        for rate in [8000, 16000, 44100, 48000, 96000] {
            let pcm = resample(&vec![0.5; rate as usize], rate).unwrap();
            assert_eq!(pcm.len(), RATE as usize);
            assert!(pcm.iter().all(|&v| (v - 16384).abs() <= 1));
        }
        assert!(transcribe(&vec![0; RATE as usize], || false).is_err());
        assert!(transcribe(&[], || true).unwrap().is_none());
    }

    #[test]
    #[ignore = "requires installed Windows Mandarin voice and offline dictation engine"]
    fn recognizes_open_dictation_from_real_mandarin_audio() {
        let audio = crate::programme_pcm("今天天气很好。", &|| false)
            .unwrap()
            .unwrap();
        let normalized: Vec<_> = audio.into_iter().map(|v| f32::from(v) / 32768.).collect();
        let pcm = resample(&normalized, 48_000).unwrap();
        let text = transcribe(&pcm, || false).unwrap().unwrap();
        eprintln!("Chinese dictation: {text}");
        let recognizer = Prepared::prepare().unwrap();
        let start = Instant::now();
        let ready = transcribe_prepared(Some(recognizer), &pcm, || false)
            .unwrap()
            .unwrap();
        assert!(
            ready.contains("天气"),
            "unexpected prepared transcript: {ready}"
        );
        eprintln!("Prepared loopback {} ms", start.elapsed().as_millis());
        let cancelled = Prepared::prepare().unwrap();
        assert!(
            transcribe_prepared(Some(cancelled), &pcm, || true)
                .unwrap()
                .is_none()
        );
        assert!(text.contains("天气"), "unexpected transcript: {text}");
    }
}

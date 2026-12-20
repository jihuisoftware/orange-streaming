//! Render only an installed Mandarin voice to programme PCM. Never invoke
//! system playback, and never replace an explicitly selected missing voice.
use block2::RcBlock;
use objc2::{AnyThread, rc::autoreleasepool, runtime::AnyObject};
use objc2_avf_audio::{
    AVAudioBuffer, AVAudioPCMBuffer, AVSpeechBoundary, AVSpeechSynthesisVoice, AVSpeechSynthesizer,
    AVSpeechUtterance, AVSpeechUtteranceDefaultSpeechRate,
};
use objc2_foundation::NSString;
use orange_program::presenter::{InstalledVoice, Voice};
use std::{
    ptr::NonNull,
    sync::mpsc,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, &'static str>;
const FAILED: &str = "Mac 中文播报合成失败";
pub fn installed() -> Result<Vec<InstalledVoice>> {
    autoreleasepool(|_| unsafe {
        let voices = AVSpeechSynthesisVoice::speechVoices();
        let mut available = Vec::new();
        for i in 0..voices.count() {
            let v = voices.objectAtIndex(i);
            let language = v.language().to_string();
            let tag = language.to_ascii_lowercase();
            if tag == "zh-cn" || tag.starts_with("zh-hans") {
                available.push(InstalledVoice {
                    id: v.identifier().to_string(),
                    name: v.name().to_string(),
                    language,
                });
            }
        }
        Ok(available)
    })
}

fn chunk(buf: &AVAudioBuffer) -> Result<Option<(u32, Vec<i16>)>> {
    let obj: &AnyObject = buf;
    let pcm = obj.downcast_ref::<AVAudioPCMBuffer>().ok_or(FAILED)?;
    unsafe {
        let n = pcm.frameLength() as usize;
        if n == 0 {
            return Ok(None);
        }
        let format = pcm.format();
        let rate = format.sampleRate();
        if format.channelCount() != 1
            || !(8000.0..=96000.).contains(&rate)
            || rate.fract() != 0.
            || n > rate as usize * 4
        {
            return Err(FAILED);
        }
        let samples = if let Some(data) = pcm.floatChannelData().as_ref() {
            std::slice::from_raw_parts(data.as_ptr(), n)
                .iter()
                .map(|v| (v.clamp(-1., 1.) * 32768.).round() as i16)
                .collect()
        } else if let Some(data) = pcm.int16ChannelData().as_ref() {
            std::slice::from_raw_parts(data.as_ptr(), n).to_vec()
        } else {
            return Err(FAILED);
        };
        Ok(Some((rate as u32, samples)))
    }
}
pub fn programme_pcm_with(
    text: &str,
    settings: &Voice,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<Vec<i16>>> {
    if cancelled() {
        return Ok(None);
    }
    settings.validate().map_err(|_| FAILED)?;
    let selected = installed()?
        .into_iter()
        .find(|v| settings.id.is_empty() || v.id == settings.id)
        .ok_or("找不到指定的本机中文音色")?;
    autoreleasepool(|_| unsafe {
        let voice = AVSpeechSynthesisVoice::voiceWithIdentifier(&NSString::from_str(&selected.id))
            .ok_or(FAILED)?;
        let utterance = AVSpeechUtterance::initWithString(
            AVSpeechUtterance::alloc(),
            &NSString::from_str(text),
        );
        utterance.setVoice(Some(&voice));
        utterance
            .setRate(AVSpeechUtteranceDefaultSpeechRate * f32::from(settings.rate_percent) / 100.);
        utterance.setPitchMultiplier(f32::from(settings.pitch_percent) / 100.);
        let synth = AVSpeechSynthesizer::new();
        let (tx, rx) = mpsc::channel();
        let queued = std::sync::atomic::AtomicUsize::new(0);
        let done = RcBlock::new(move |p: NonNull<AVAudioBuffer>| {
            let part = chunk(p.as_ref());
            if let Ok(Some((hz, pcm))) = &part {
                // Never block an SDK callback, including a synchronous one.
                let count = queued.fetch_add(pcm.len(), std::sync::atomic::Ordering::Relaxed);
                if count.saturating_add(pcm.len()) > *hz as usize * 600 {
                    let _ = tx.send(Err(FAILED));
                    return;
                }
            }
            let _ = tx.send(part);
        });
        synth.writeUtterance_toBufferCallback(&utterance, RcBlock::as_ptr(&done));
        let start = Instant::now();
        let mut source = Vec::new();
        let mut rate = 0;
        loop {
            if cancelled() || start.elapsed() > Duration::from_secs(60) {
                drop(rx);
                synth.stopSpeakingAtBoundary(AVSpeechBoundary::Immediate);
                return if cancelled() {
                    Ok(None)
                } else {
                    Err("语音合成超时")
                };
            }
            match rx.recv_timeout(Duration::from_millis(15)) {
                Ok(Ok(Some((hz, samples)))) => {
                    if (rate != 0 && hz != rate) || source.len() + samples.len() > hz as usize * 600
                    {
                        return Err(FAILED);
                    }
                    rate = hz;
                    source.extend(samples);
                }
                Ok(Ok(None)) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                _ => return Err(FAILED),
            }
        }
        if source.is_empty() {
            return Err(FAILED);
        }
        let mut out = Vec::with_capacity((source.len() * 48000).div_ceil(rate as usize));
        for i in 0..(source.len() * 48000).div_ceil(rate as usize) {
            let pos = i * rate as usize;
            let j = pos / 48000;
            let t = (pos % 48000) as i64;
            out.push(
                ((i64::from(source[j]) * (48000 - t)
                    + i64::from(source[(j + 1).min(source.len() - 1)]) * t)
                    / 48000) as i16,
            );
        }
        Ok(Some(out))
    })
}

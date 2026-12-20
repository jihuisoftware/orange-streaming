//! Speech.framework only accepts the in-memory buffer after on-device Chinese
//! recognition and the user grant have both been confirmed.
use block2::RcBlock;
use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
};
use objc2_avf_audio::{AVAudioFormat, AVAudioPCMBuffer};
use objc2_foundation::{NSBundle, NSError, NSLocale, NSOperationQueue, NSString};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognizer,
    SFSpeechRecognizerAuthorizationStatus as Authorization,
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, &'static str>;
const UNAVAILABLE: &str = "当前系统没有可用的本机中文语音识别，请检查语言资源或使用文字";
const DENIED: &str = "请在系统设置中允许 Orange Streaming 使用语音识别";
fn recognizer() -> Result<Retained<SFSpeechRecognizer>> {
    let locale = NSLocale::localeWithLocaleIdentifier(&NSString::from_str("zh-CN"));
    unsafe {
        if SFSpeechRecognizer::authorizationStatus() != Authorization::Authorized {
            return Err(DENIED);
        }
        let service = SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale)
            .ok_or(UNAVAILABLE)?;
        let selected = service
            .locale()
            .localeIdentifier()
            .to_string()
            .replace('_', "-");
        if !selected.starts_with("zh-")
            || !selected.ends_with("-CN")
            || !service.isAvailable()
            || !service.supportsOnDeviceRecognition()
        {
            return Err(UNAVAILABLE);
        }
        Ok(service)
    }
}
pub(super) fn authorize() -> Result<()> {
    autoreleasepool(|_| unsafe {
        if NSBundle::mainBundle()
            .objectForInfoDictionaryKey(&NSString::from_str("NSSpeechRecognitionUsageDescription"))
            .is_none()
        {
            return Err("请从 Orange Streaming.app 使用语音提问");
        }
        if SFSpeechRecognizer::authorizationStatus() == Authorization::NotDetermined {
            let (tx, rx) = mpsc::sync_channel(1);
            let handler = RcBlock::new(move |result: Authorization| {
                let _ = tx.try_send(result == Authorization::Authorized);
            });
            SFSpeechRecognizer::requestAuthorization(&handler);
            if rx.recv_timeout(Duration::from_secs(60)) != Ok(true) {
                return Err(DENIED);
            }
        }
        recognizer().map(drop)
    })
}
pub(super) fn transcribe(pcm: &[i16], cancelled: impl Fn() -> bool) -> Result<Option<String>> {
    autoreleasepool(|_| unsafe {
        if cancelled() {
            return Ok(None);
        }
        let service = recognizer()?;
        let queue = NSOperationQueue::new();
        service.setQueue(&queue);
        let request = SFSpeechAudioBufferRecognitionRequest::new();
        request.setShouldReportPartialResults(false);
        request.setRequiresOnDeviceRecognition(true);
        if !request.requiresOnDeviceRecognition() || !service.supportsOnDeviceRecognition() {
            return Err(UNAVAILABLE);
        }
        let format = AVAudioFormat::initStandardFormatWithSampleRate_channels(
            AVAudioFormat::alloc(),
            48000.,
            1,
        )
        .ok_or(UNAVAILABLE)?;
        let count = u32::try_from(pcm.len()).map_err(|_| UNAVAILABLE)?;
        let audio = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(
            AVAudioPCMBuffer::alloc(),
            &format,
            count,
        )
        .ok_or(UNAVAILABLE)?;
        if count == 0 || count > audio.frameCapacity() {
            return Err(UNAVAILABLE);
        }
        audio.setFrameLength(count);
        // Standard mono Float32 PCM has one non-interleaved channel. The
        // buffer was allocated above and is private until appendAudioPCMBuffer.
        let channel = audio.floatChannelData().as_ref().ok_or(UNAVAILABLE)?;
        let samples = std::slice::from_raw_parts_mut(channel.as_ptr(), pcm.len());
        for (dst, &n) in samples.iter_mut().zip(pcm) {
            *dst = f32::from(n) / 32768.;
        }
        if cancelled() {
            return Ok(None);
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let done = RcBlock::new(
            move |value: *mut SFSpeechRecognitionResult, error: *mut NSError| {
                if !error.is_null() {
                    let _ = tx.try_send(Err("本机语音转写失败，请重试或打字"));
                    return;
                }
                // Copy the string before the callback releases its result.
                if let Some(result) = value.as_ref()
                    && result.isFinal()
                {
                    let _ =
                        tx.try_send(Ok(result.bestTranscription().formattedString().to_string()));
                }
            },
        );
        let task = service.recognitionTaskWithRequest_resultHandler(&request, &done);
        request.appendAudioPCMBuffer(&audio);
        request.endAudio();
        let until = Instant::now() + Duration::from_secs(45);
        loop {
            if cancelled() {
                task.cancel();
                return Ok(None);
            }
            if Instant::now() >= until {
                task.cancel();
                return Err("本机语音转写超时");
            }
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(result) => return result.map(Some),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return Err(UNAVAILABLE),
            }
        }
    })
}

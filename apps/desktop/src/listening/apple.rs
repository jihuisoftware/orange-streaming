//! Shared default-output AVAudioEngine for audition and live listening.
//! This graph never attaches an input node.
use super::{Result, SAMPLES};
use block2::RcBlock;
use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
};
use objc2_avf_audio::{AVAudioEngine, AVAudioFormat, AVAudioPCMBuffer, AVAudioPlayerNode};
use std::sync::Arc;

fn output_id() -> Result<u32> {
    use objc2_core_audio::{
        AudioObjectGetPropertyData, AudioObjectPropertyAddress,
        kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyElementMain,
        kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    };
    use std::ptr::NonNull;
    let mut address = AudioObjectPropertyAddress {
        mSelector: kAudioHardwarePropertyDefaultOutputDevice,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut id = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // The default output property is exactly one AudioDeviceID.
    let status = unsafe {
        AudioObjectGetPropertyData(
            kAudioObjectSystemObject as u32,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut id).cast(),
        )
    };
    if status != 0 || size != 4 || id == 0 {
        return Err("无法确认 Mac 默认播放设备".into());
    }
    Ok(id)
}

pub(crate) struct Sink {
    pub id: String,
    pub label: String,
    output: u32,
    origin: Option<u64>,
    engine: Retained<AVAudioEngine>,
    node: Retained<AVAudioPlayerNode>,
    format: Retained<AVAudioFormat>,
    queued: Arc<()>,
    next: Option<u64>,
}
impl Sink {
    pub fn open(wanted: &str) -> Result<Self> {
        if !wanted.is_empty() {
            return Err("请使用 Mac 系统默认输出".into());
        }
        let output = output_id()?;
        autoreleasepool(|_| unsafe {
            let engine = AVAudioEngine::new();
            let hardware = engine.outputNode().outputFormatForBus(0);
            if hardware.channelCount() == 0 || !(8000.0..=384000.).contains(&hardware.sampleRate())
            {
                return Err("Mac 系统没有可用的默认音频输出".into());
            }
            let format = AVAudioFormat::initStandardFormatWithSampleRate_channels(
                AVAudioFormat::alloc(),
                48000.,
                1,
            )
            .ok_or("无法设置试听格式")?;
            let node = AVAudioPlayerNode::new();
            engine.attachNode(&node);
            engine.connect_to_format(&node, &engine.mainMixerNode(), Some(&format));
            engine
                .startAndReturnError()
                .map_err(|_| "无法启动 Mac 试听输出")?;
            if output != output_id()? {
                engine.stop();
                return Err("播放设备已变化".into());
            }
            Ok(Self {
                id: format!("mac-output-{output}"),
                label: "Mac 系统默认输出".into(),
                output,
                origin: None,
                engine,
                node,
                format,
                queued: Arc::new(()),
                next: None,
            })
        })
    }
    pub fn still_default(&self) -> Result<bool> {
        Ok(unsafe { self.engine.isRunning() } && output_id()? == self.output)
    }
    pub fn reset(&mut self) -> Result<()> {
        unsafe {
            self.node.stop();
        }
        self.next = None;
        self.origin = None;
        self.queued = Arc::new(());
        Ok(())
    }
    pub fn playing_sample(&self) -> Result<Option<u64>> {
        let (Some(origin), Some(next)) = (self.origin, self.next) else {
            return Ok(None);
        };
        Ok(autoreleasepool(|_| unsafe {
            let render = self.node.lastRenderTime()?;
            let time = self.node.playerTimeForNodeTime(&render)?;
            if !time.isSampleTimeValid() || time.sampleRate() != 48000. {
                return None;
            }
            let offset = u64::try_from(time.sampleTime()).ok()?;
            Some(origin.saturating_add(offset).min(next))
        }))
    }
    pub fn write(&mut self, sample: u64, pcm: &[i16; SAMPLES], gain: u8) -> Result<(bool, u16)> {
        // Each completion block retains one token. No application state or
        // pointers into Rust sample storage are shared with the render callback.
        let reset =
            self.next.is_some_and(|next| next != sample) || Arc::strong_count(&self.queued) > 4;
        if reset {
            self.reset()?;
        }
        autoreleasepool(|_| unsafe {
            if !self.engine.isRunning() {
                return Err("Mac 音频输出已停止".into());
            }
            let frames = SAMPLES as u32;
            let buffer = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(
                AVAudioPCMBuffer::alloc(),
                &self.format,
                frames,
            )
            .ok_or("无法建立试听缓冲区")?;
            buffer.setFrameLength(frames);
            // The standard mono format has exactly one noninterleaved float plane.
            let plane = buffer
                .floatChannelData()
                .as_ref()
                .ok_or("无效的试听缓冲区")?;
            let out = std::slice::from_raw_parts_mut(plane.as_ptr(), SAMPLES);
            let mut peak = 0;
            for (dst, &src) in out.iter_mut().zip(pcm) {
                peak = peak.max((u32::from(src.unsigned_abs()) * u32::from(gain) / 100) as u16);
                *dst = f32::from(src) * f32::from(gain) / 3276800.;
            }
            let token = self.queued.clone();
            let done = RcBlock::new(move || {
                let _ = &token;
            });
            self.node
                .scheduleBuffer_completionHandler(&buffer, RcBlock::as_ptr(&done));
            if self.next.is_some() && !self.node.isPlaying() {
                self.node.play();
            }
            self.origin.get_or_insert(sample);
            self.next = Some(sample + SAMPLES as u64);
            Ok((reset, peak))
        })
    }
}
impl Drop for Sink {
    fn drop(&mut self) {
        autoreleasepool(|_| unsafe {
            self.node.stop();
            self.engine.stop();
        });
    }
}

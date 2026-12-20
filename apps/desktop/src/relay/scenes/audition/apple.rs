//! Default-output AVAudioEngine. This graph never attaches an input node.
use super::{Result, SAMPLES};
use block2::RcBlock;
use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
};
use objc2_avf_audio::{AVAudioEngine, AVAudioFormat, AVAudioPCMBuffer, AVAudioPlayerNode};
use std::sync::Arc;

pub(super) struct Sink {
    engine: Retained<AVAudioEngine>,
    node: Retained<AVAudioPlayerNode>,
    format: Retained<AVAudioFormat>,
    queued: Arc<()>,
    next: Option<u64>,
}
impl Sink {
    pub(super) fn open(_: &str) -> Result<Self> {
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
            Ok(Self {
                engine,
                node,
                format,
                queued: Arc::new(()),
                next: None,
            })
        })
    }
    pub(super) fn still_default(&self) -> Result<bool> {
        Ok(unsafe { self.engine.isRunning() })
    }
    pub(super) fn reset(&mut self) -> Result<()> {
        unsafe {
            self.node.stop();
        }
        self.next = None;
        self.queued = Arc::new(());
        Ok(())
    }
    pub(super) fn write(&mut self, sample: u64, pcm: &[i16; SAMPLES], gain: u8) -> Result<()> {
        // Each completion block retains one token. No application state or
        // pointers into Rust sample storage are shared with the render callback.
        if self.next.is_some_and(|next| next != sample) || Arc::strong_count(&self.queued) > 4 {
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
            for (dst, &src) in out.iter_mut().zip(pcm) {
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
            self.next = Some(sample + SAMPLES as u64);
            Ok(())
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

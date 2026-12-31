//! AVAudioEngine for audition and live listening.
//! This graph never attaches an input node.
use super::{Result, SAMPLES, hal};
use block2::RcBlock;
use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
};
use objc2_avf_audio::{AVAudioEngine, AVAudioFormat, AVAudioPCMBuffer, AVAudioPlayerNode};
use std::sync::Arc;

pub(super) fn outputs() -> Result<super::Devices> {
    hal::outputs()
}

pub(crate) struct Sink {
    pub id: String,
    pub label: String,
    route: hal::Route,
    origin: Option<u64>,
    engine: Retained<AVAudioEngine>,
    node: Retained<AVAudioPlayerNode>,
    format: Retained<AVAudioFormat>,
    queued: Arc<()>,
    next: Option<u64>,
}
impl Sink {
    pub fn open(wanted: &str) -> Result<Self> {
        autoreleasepool(|_| unsafe {
            let engine = AVAudioEngine::new();
            let route = hal::Route::bind(&engine, wanted)?;
            let hardware = engine.outputNode().outputFormatForBus(0);
            if hardware.channelCount() == 0 || !(8000.0..=384000.).contains(&hardware.sampleRate())
            {
                return Err("Mac 播放设备没有可用的输出格式".into());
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
            if let Err(error) = route.verify(&engine) {
                engine.stop();
                return Err(error);
            }
            Ok(Self {
                id: format!("mac-output-{}", route.endpoint.id),
                label: route.endpoint.name.clone(),
                route,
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
        Ok(unsafe { self.engine.isRunning() }
            && autoreleasepool(|_| self.route.verify(&self.engine)).is_ok())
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
            self.route.before_write(&self.engine)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unavailable_route_never_opens_default_playback() {
        // A real HAL ID is always positive. This does not require an output
        // on the test host, nor does it start playback on a working device.
        assert!(Sink::open("0:missing").is_err());
    }

    #[test]
    #[ignore = "needs an explicitly selected non-default Mac output and its playback clock"]
    fn selected_output_advances_silently_without_changing_the_system_default() -> Result<()> {
        use std::time::Duration;
        let label = std::env::var("ORANGE_TEST_MAC_OUTPUT")?;
        let mut available = outputs()?.into_iter().filter(|(_, name)| *name == label);
        let (key, _) = available.next().ok_or("selected output unavailable")?;
        if available.next().is_some() {
            return Err("ambiguous output name".into());
        }
        let before = hal::default_id()?;
        let mut sink = Sink::open(&key)?;
        assert_ne!(sink.route.endpoint.id, before);
        let mut first = None;
        let mut last = None;
        for block in 0..150 {
            let (reset, peak) = sink.write(block * SAMPLES as u64, &[0; SAMPLES], 0)?;
            assert_eq!(peak, 0);
            if reset {
                first = None;
                last = None;
            }
            std::thread::sleep(Duration::from_secs_f64(SAMPLES as f64 / 48000.));
            if let Some(sample) = sink.playing_sample()? {
                first.get_or_insert(sample);
                last = Some(sample);
            }
        }
        assert!(
            first
                .zip(last)
                .is_some_and(|(a, b)| b.saturating_sub(a) >= 4800)
        );
        assert_eq!(before, hal::default_id()?);
        drop(sink);
        assert_eq!(before, hal::default_id()?);
        Ok(())
    }
}

//! Apple codecs, owned by the programme thread. Feed their compressed access
//! units into the same H.264/AAC packet, RTMP and recording paths as Windows.
use super::{Message, RATE, Result, avcc};
use block2::RcBlock;
use bytes::Bytes;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::{
    CMSampleBuffer, CMTime, CMVideoFormatDescriptionGetH264ParameterSetAtIndex,
    kCMVideoCodecType_H264,
};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferPool, kCVImageBufferYCbCrMatrix_ITU_R_601_4,
    kCVPixelBufferHeightKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey,
    kCVPixelFormatType_32BGRA, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange as NV12,
};
use objc2_video_toolbox::*;
use orange_program::video::{Encoder, Profile};
use std::{
    ptr::{self, NonNull},
    sync::mpsc,
    time::{Duration, Instant},
};
mod audio;
mod pixels;
pub use audio::AudioEncoder;

const ID: &str = "00000000000000000000000061766331";
pub fn encoders() -> Result<Vec<Encoder>> {
    Ok(vec![Encoder {
        id: ID.into(),
        name: "Apple VideoToolbox · H.264".into(),
    }])
}

fn check(status: i32, step: &str) -> Result<()> {
    if status != 0 {
        return Err(format!("{step} (OSStatus {status})").into());
    }
    Ok(())
}

struct AccessUnit {
    header: Bytes,
    nalu_size: usize,
    payload: Vec<u8>,
}
fn extract(sample: &CMSampleBuffer) -> Result<AccessUnit> {
    // Pointers returned by CoreMedia remain valid while the format
    // description is retained. Only owned byte arrays enter the channel.
    unsafe {
        if !sample.is_valid() || !sample.data_is_ready() || sample.num_samples() != 1 {
            return Err("invalid VideoToolbox sample".into());
        }
        let desc = sample
            .format_description()
            .ok_or("missing H.264 description")?;
        let mut unit_width = 0;
        let mut parameter = |index| -> Result<Vec<u8>> {
            let mut address = ptr::null();
            let mut size = 0;
            let mut count = 0;
            check(
                CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                    &desc,
                    index,
                    &mut address,
                    &mut size,
                    &mut count,
                    &mut unit_width,
                ),
                "H.264 初始化参数",
            )?;
            if address.is_null() || count != 2 || size == 0 || size > 65535 {
                return Err("unsupported AVC configuration".into());
            }
            Ok(std::slice::from_raw_parts(address, size).to_vec())
        };
        let header = avcc::config(&parameter(0)?, &parameter(1)?)?;
        let block = sample.data_buffer().ok_or("empty encoded frame")?;
        let len = block.data_length();
        if !(1..=32 * 1024 * 1024).contains(&len) {
            return Err("invalid encoded picture length".into());
        }
        let mut payload = vec![0; len];
        check(
            block.copy_data_bytes(0, len, NonNull::from(&mut payload[0]).cast()),
            "H.264 数据读取",
        )?;
        Ok(AccessUnit {
            header,
            nalu_size: unit_width as usize,
            payload,
        })
    }
}

struct Session(CFRetained<VTCompressionSession>);
impl Drop for Session {
    fn drop(&mut self) {
        unsafe { self.0.invalidate() }
    }
}
pub struct VideoEncoder {
    accelerated: Option<bool>,
    phases_us: Option<[u32; 3]>,
    session: Session,
    pool: Option<CFRetained<CVPixelBufferPool>>,
    width: usize,
    height: usize,
    format: u32,
    header: Bytes,
    sample: u64,
    refresh: bool,
    step: u64,
}
impl VideoEncoder {
    pub fn new(w: u32, h: u32, profile: &Profile) -> Result<Self> {
        Self::select(w, h, profile, false)
    }

    pub fn concurrent(w: u32, h: u32, profile: &Profile) -> Result<Self> {
        Self::select(w, h, profile, true)
    }

    fn select(w: u32, h: u32, profile: &Profile, concurrent: bool) -> Result<Self> {
        profile.validate()?;
        if w.min(h) < 16
            || w.max(h) > 1920
            || w.min(h) > 1080
            || !w.is_multiple_of(2)
            || !h.is_multiple_of(2)
        {
            return Err("unsupported video dimensions".into());
        }
        if profile.encoder.as_deref().is_some_and(|key| key != ID) {
            return Err("请重新选择本机视频编码器".into());
        }
        // Keep the packed fallback until the exact 420v pool, compression
        // properties and a real test IDR have all succeeded on this Mac.
        #[cfg(target_arch = "x86_64")]
        let direct = std::is_x86_feature_detected!("avx2");
        #[cfg(not(target_arch = "x86_64"))]
        let direct = cfg!(all(target_arch = "aarch64", target_feature = "neon"));
        // Test the accelerated path before exposing any headers. A machine
        // without a compatible hardware session must still be able to start.
        let open = |format| {
            if concurrent && let Ok(codec) = Self::open(w, h, profile, format, true) {
                return Ok(codec);
            }
            Self::open(w, h, profile, format, false)
        };
        if direct && let Ok(encoder) = open(NV12) {
            return Ok(encoder);
        }
        open(kCVPixelFormatType_32BGRA)
    }

    fn open(w: u32, h: u32, profile: &Profile, format: u32, concurrent: bool) -> Result<Self> {
        let mut raw = ptr::null_mut();
        // All properties are set before the first frame. No reordered frames:
        // the wire format uses a zero composition offset and decode time = PTS.
        let session = unsafe {
            // Ask VideoToolbox to negotiate a source pool for the exact
            // input format that this encoder writes.
            let source = CFDictionary::from_slices(
                &[
                    kCVPixelBufferPixelFormatTypeKey,
                    kCVPixelBufferWidthKey,
                    kCVPixelBufferHeightKey,
                ],
                &[
                    &*CFNumber::new_i32(format as i32),
                    &*CFNumber::new_i32(w as i32),
                    &*CFNumber::new_i32(h as i32),
                ],
            );
            let specification = concurrent.then(|| {
                CFDictionary::from_slices(
                    &[kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder],
                    &[CFBoolean::new(true)],
                )
            });
            check(
                VTCompressionSession::create(
                    None,
                    w as i32,
                    h as i32,
                    kCMVideoCodecType_H264,
                    specification.as_ref().map(|spec| spec.as_opaque()),
                    Some(source.as_opaque()),
                    None,
                    None,
                    ptr::null_mut(),
                    NonNull::from(&mut raw),
                ),
                "创建视频编码器",
            )?;
            let session = Session(CFRetained::from_raw(
                NonNull::new(raw).ok_or("empty compression session")?,
            ));
            let set = |key: &CFString, value: &CFType| {
                check(
                    VTSessionSetProperty(&session.0, key, Some(value)),
                    "视频编码参数",
                )
            };
            set(kVTCompressionPropertyKey_RealTime, CFBoolean::new(true))?;
            if concurrent {
                // Optional, also for software fallback. Keep the configured
                // profile, rate, bitrate, key interval and zero reordering.
                let _ = VTSessionSetProperty(
                    &session.0,
                    kVTCompressionPropertyKey_PrioritizeEncodingSpeedOverQuality,
                    Some(CFBoolean::new(true)),
                );
            }
            if format == NV12 {
                // Do not label the limited-range BT.601 conversion as BT.709.
                set(
                    kVTCompressionPropertyKey_YCbCrMatrix,
                    kCVImageBufferYCbCrMatrix_ITU_R_601_4,
                )?;
            }
            // Ask for immediate frame delivery on encoders that support it.
            // The programme dispatch deadline remains shared by all outputs.
            let _ = VTSessionSetProperty(
                &session.0,
                kVTCompressionPropertyKey_MaxFrameDelayCount,
                Some(&CFNumber::new_i32(0)),
            );
            set(
                kVTCompressionPropertyKey_AllowFrameReordering,
                CFBoolean::new(false),
            )?;
            set(
                kVTCompressionPropertyKey_ProfileLevel,
                kVTProfileLevel_H264_Baseline_AutoLevel,
            )?;
            let fps = CFNumber::new_i32(profile.rate.fps() as i32);
            set(kVTCompressionPropertyKey_MaxKeyFrameInterval, &fps)?;
            set(kVTCompressionPropertyKey_ExpectedFrameRate, &fps)?;
            set(
                kVTCompressionPropertyKey_AverageBitRate,
                &CFNumber::new_i32((profile.bitrate_kbps * 1000) as i32),
            )?;
            check(session.0.prepare_to_encode_frames(), "准备 H.264 编码")?;
            session
        };
        let mut encoder = Self {
            accelerated: None,
            phases_us: None,
            // SAFETY: the prepared session outlives all frame submissions.
            // No compression properties change after preparation.
            pool: unsafe { session.0.pixel_buffer_pool() },
            session,
            format,
            width: w as usize,
            height: h as usize,
            header: Bytes::new(),
            sample: 0,
            refresh: false,
            step: profile.rate.samples() as u64,
        };
        if format == NV12 && encoder.pool.is_none() {
            return Err("no NV12 pool available".into());
        }
        // The SPS/PPS only exist after a real sample is encoded. Discard this
        // frame, then explicitly request another IDR for programme sample zero.
        let first = encoder.encode(&vec![0; w as usize * h as usize * 4], 0, true)?;
        avcc::frame(&first.payload, first.nalu_size, 0, true)?;
        encoder.header = first.header;
        encoder.accelerated = encoder.read_acceleration();
        Ok(encoder)
    }
    pub fn accelerated(&self) -> Option<bool> {
        self.accelerated
    }

    fn read_acceleration(&self) -> Option<bool> {
        let mut raw = ptr::null_mut::<CFType>();
        // SAFETY: the output is a CFTypeRef with copy ownership. Check the
        // dynamic type before reading and release even an unexpected type.
        unsafe {
            let status = VTSessionCopyProperty(
                &self.session.0,
                kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder,
                None,
                (&raw mut raw).cast(),
            );
            if status != 0 {
                return None;
            }
            let value = CFRetained::from_raw(NonNull::new(raw)?);
            Some(value.downcast::<CFBoolean>().ok()?.value())
        }
    }

    fn pixel_buffer(&self, rgba: &[u8]) -> Result<CFRetained<CVPixelBuffer>> {
        let (w, h) = (self.width, self.height);
        if rgba.len() != 4 * w * h {
            return Err("invalid programme frame size".into());
        }
        let mut raw = ptr::null_mut();
        unsafe {
            let status = if let Some(pool) = &self.pool {
                // Request a new lease for each frame. The compressor may
                // still retain an older buffer after its callback returns.
                CVPixelBufferPool::create_pixel_buffer(None, pool, NonNull::from(&mut raw))
            } else {
                CVPixelBufferCreate(None, w, h, self.format, None, NonNull::from(&mut raw))
            };
            check(status, "创建视频画面")?;
            let buffer = CFRetained::from_raw(NonNull::new(raw).ok_or("missing pixel buffer")?);
            // SAFETY: the fresh pool lease is exclusively ours until encode().
            pixels::fill(&buffer, self.format, w, h, rgba)?;
            Ok(buffer)
        }
    }
    pub fn phases_us(&self) -> Option<[u32; 3]> {
        self.phases_us
    }

    fn encode(&mut self, rgba: &[u8], at: u64, key: bool) -> Result<AccessUnit> {
        self.phases_us = None;
        let start = Instant::now();
        let buffer = self.pixel_buffer(rgba)?;
        let prepared = Instant::now();
        let (tx, rx) = mpsc::sync_channel(1);
        let callback = RcBlock::new(
            move |status: i32, flags: VTEncodeInfoFlags, sample: *mut CMSampleBuffer| {
                let result: Result<AccessUnit> = if status != 0
                    || flags.contains(VTEncodeInfoFlags::FrameDropped)
                    || sample.is_null()
                {
                    Err(format!("VideoToolbox dropped frame ({status})").into())
                } else {
                    // The SDK owns this sample for the duration of the callback.
                    extract(unsafe { &*sample })
                };
                let _ = tx.try_send(result);
            },
        );
        let (submitted, result) = unsafe {
            let force = key.then(|| {
                CFDictionary::from_slices(
                    &[kVTEncodeFrameOptionKey_ForceKeyFrame],
                    &[CFBoolean::new(true)],
                )
            });
            let pts = CMTime::new(at.try_into()?, RATE as i32);
            let duration = CMTime::new(self.step as i64, RATE as i32);
            check(
                self.session.0.encode_frame_with_output_handler(
                    &buffer,
                    pts,
                    duration,
                    force.as_ref().map(|options| options.as_opaque()),
                    ptr::null_mut(),
                    RcBlock::as_ptr(&callback),
                ),
                "提交 H.264 视频帧",
            )?;
            let submitted = Instant::now();
            // A synchronous callback is part of submission. A delayed one
            // includes the drain and the wait for the owned access unit.
            let result = if let Ok(result) = rx.try_recv() {
                result
            } else {
                check(self.session.0.complete_frames(pts), "等待 H.264 视频帧")?;
                rx.recv_timeout(Duration::from_secs(3))
                    .map_err(|_| "H.264 编码器未返回画面")?
            };
            (submitted, result)
        };
        let micros = |d: Duration| d.as_micros().min(u128::from(u32::MAX)) as u32;
        self.phases_us = Some([
            micros(prepared.duration_since(start)),
            micros(submitted.duration_since(prepared)),
            micros(submitted.elapsed()),
        ]);
        result
    }
    #[cfg(test)]
    pub(super) fn has_source_pool(&self) -> bool {
        eprintln!(
            "\n::notice title=VideoToolbox input::{} source, pool {}",
            if self.format == NV12 { "420v" } else { "BGRA" },
            self.pool.is_some()
        );
        self.pool.is_some()
    }
    pub fn header(&self) -> Result<Message> {
        Ok(Message::Video(0, self.header.clone()))
    }
    pub fn request_keyframe(&mut self) {
        self.refresh = true;
    }
    /// A recovered encoder resumes on the programme clock. A gap skips
    /// samples instead of presenting the next picture at a past timestamp.
    pub fn frame_at(&mut self, rgba: &[u8], at: u64, key: bool) -> Result<Vec<Message>> {
        if at < self.sample {
            return Err("video clock moved backwards".into());
        }
        if key || at != self.sample {
            self.request_keyframe();
        }
        self.sample = at;
        self.frame(rgba)
    }
    pub fn frame(&mut self, rgba: &[u8]) -> Result<Vec<Message>> {
        let key = self.sample.is_multiple_of(RATE as u64);
        let refresh = std::mem::take(&mut self.refresh);
        let unit = self.encode(rgba, self.sample + self.step, key || refresh)?;
        if unit.header != self.header {
            return Err("H.264 参数在播出中发生变化".into());
        }
        let frame = avcc::frame(&unit.payload, unit.nalu_size, self.sample, key)?;
        self.sample += self.step;
        Ok(vec![frame])
    }
}

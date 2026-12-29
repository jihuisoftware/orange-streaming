//! Media Foundation transforms, owned by one MTA programme thread.
mod catalog;
mod events;
#[cfg(test)]
mod tests;
use crate::rtmp::Message;
use ::windows::Win32::Media::MediaFoundation::*;
use ::windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use ::windows::Win32::System::Variant::VARIANT;
use ::windows::core::{GUID, Interface};
use bytes::Bytes;
use orange_program::video::{Encoder, Profile};
use std::io;
use std::mem::ManuallyDrop;
use std::rc::Rc;

use super::{RATE, Result};
fn hns(sample: u64) -> i64 {
    (u128::from(sample) * 10_000_000 / RATE as u128) as i64
}
fn pair(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

struct Runtime(std::marker::PhantomData<Rc<()>>);
impl Runtime {
    fn start() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(e.into());
            }
        }
        Ok(Self(std::marker::PhantomData))
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

struct Transform {
    mft: IMFTransform,
    info: MFT_OUTPUT_STREAM_INFO,
    events: Option<events::Events>,
    _active: Option<events::Active>,
}
impl Transform {
    fn configure(
        class: &GUID,
        selected: Option<catalog::Device>,
        input: &IMFMediaType,
        output: &IMFMediaType,
        video_rate: Option<u32>,
    ) -> Result<Self> {
        unsafe {
            let hardware = selected.as_ref().is_some_and(|d| d.hardware);
            let active = selected.map(|d| events::Active(d.activation));
            let mft: IMFTransform = match &active {
                Some(d) => d.0.ActivateObject()?,
                None => CoCreateInstance(class, None, CLSCTX_INPROC_SERVER)?,
            };
            let events = hardware.then(|| events::Events::unlock(&mft)).transpose()?;
            if let Some(fps) = video_rate {
                let codec: ICodecAPI = mft.cast()?;
                if hardware {
                    let _ = codec.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true));
                    let _ = codec
                        .SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &VARIANT::from(0u32));
                }
                codec.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(fps))?;
                let _ = mft.GetAttributes()?.SetUINT32(&MF_LOW_LATENCY, 1);
                mft.SetOutputType(0, output, 0)?;
                mft.SetInputType(0, input, 0)?;
            } else {
                mft.SetInputType(0, input, 0)?;
                mft.SetOutputType(0, output, 0)?;
            }
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let info = mft.GetOutputStreamInfo(0)?;
            Ok(Self {
                mft,
                info,
                events,
                _active: active,
            })
        }
    }
    fn header(&self, key: &GUID) -> Result<Vec<u8>> {
        unsafe {
            let mt = self.mft.GetOutputCurrentType(0)?;
            let mut data = vec![0; mt.GetBlobSize(key)? as usize];
            mt.GetBlob(key, &mut data, None)?;
            Ok(data)
        }
    }
    fn push(&mut self, data: &[u8], at: u64, samples: u64) -> Result<Vec<(u32, Vec<u8>)>> {
        unsafe {
            let sample = MFCreateSample()?;
            let buf = MFCreateMemoryBuffer(data.len().try_into()?)?;
            let mut dst = std::ptr::null_mut();
            buf.Lock(&mut dst, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
            buf.Unlock()?;
            buf.SetCurrentLength(data.len() as u32)?;
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime(hns(at))?;
            sample.SetSampleDuration(hns(at + samples) - hns(at))?;
            if let Some(mut events) = self.events.take() {
                let result = events.submit(self, &sample);
                self.events = Some(events);
                return result;
            }
            self.mft.ProcessInput(0, &sample, 0)?;
        }
        self.collect(false)
    }
    fn collect(&mut self, single: bool) -> Result<Vec<(u32, Vec<u8>)>> {
        let mut output = Vec::new();
        loop {
            unsafe {
                let sample = if self.info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0
                {
                    None
                } else {
                    let sample = MFCreateSample()?;
                    let buffer = MFCreateAlignedMemoryBuffer(
                        self.info.cbSize.max(1),
                        self.info
                            .cbAlignment
                            .max(1)
                            .checked_next_power_of_two()
                            .ok_or("invalid encoder buffer alignment")?
                            - 1,
                    )?;
                    sample.AddBuffer(&buffer)?;
                    Some(sample)
                };
                let mut desc = MFT_OUTPUT_DATA_BUFFER {
                    pSample: ManuallyDrop::new(sample),
                    ..Default::default()
                };
                let result = self
                    .mft
                    .ProcessOutput(0, std::slice::from_mut(&mut desc), &mut 0);
                // These COM references belong to the caller even on failure.
                let sample = ManuallyDrop::take(&mut desc.pSample);
                drop(ManuallyDrop::take(&mut desc.pEvents));
                match result {
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                    Err(e) if single && e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        let mt = self.mft.GetOutputAvailableType(0, 0)?;
                        if mt.GetGUID(&MF_MT_SUBTYPE)? != MFVideoFormat_H264 {
                            return Err("hardware encoder format changed".into());
                        }
                        self.mft.SetOutputType(0, &mt, 0)?;
                        self.info = self.mft.GetOutputStreamInfo(0)?;
                        // The notification covered the format change. Wait for
                        // the next HaveOutput event before pulling its sample.
                        break;
                    }
                    Err(e) => return Err(e.into()),
                    Ok(()) => {}
                }
                let sample = sample.ok_or("encoder returned no sample")?;
                let ts = (sample.GetSampleTime()?.max(0) / 10_000) as u32;
                let buf = sample.ConvertToContiguousBuffer()?;
                let mut data = std::ptr::null_mut();
                let mut size = 0;
                buf.Lock(&mut data, None, Some(&mut size))?;
                let bytes = if size > 0 {
                    std::slice::from_raw_parts(data, size as usize).to_vec()
                } else {
                    Vec::new()
                };
                buf.Unlock()?;
                if !bytes.is_empty() {
                    output.push((ts, bytes));
                }
                if single {
                    break;
                }
            }
        }
        Ok(output)
    }
}

fn video_type(sub: &GUID, w: u32, h: u32, profile: &Profile) -> Result<IMFMediaType> {
    unsafe {
        let ty = MFCreateMediaType()?;
        ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        ty.SetGUID(&MF_MT_SUBTYPE, sub)?;
        ty.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
        ty.SetUINT64(&MF_MT_FRAME_RATE, pair(profile.rate.fps(), 1))?;
        ty.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        ty.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT601.0 as u32)?;
        ty.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        ty.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        ty.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_sRGB.0 as u32)?;
        ty.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        if sub == &MFVideoFormat_H264 {
            ty.SetUINT32(&MF_MT_AVG_BITRATE, profile.bitrate_kbps * 1000)?;
            ty.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base.0 as u32)?;
        }
        Ok(ty)
    }
}
fn audio_type(sub: &GUID) -> Result<IMFMediaType> {
    unsafe {
        let ty = MFCreateMediaType()?;
        ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        ty.SetGUID(&MF_MT_SUBTYPE, sub)?;
        ty.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
        ty.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
        ty.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        if sub == &MFAudioFormat_AAC {
            ty.SetUINT32(
                &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
                orange_program::video::AAC_KBPS * 125,
            )?;
            ty.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
        } else {
            ty.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2)?;
            ty.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE as u32 * 2)?;
        }
        Ok(ty)
    }
}

/// Convert opaque sRGB frames to limited-range BT.601 NV12. Average chroma across each 2x2 block.
fn rgba_nv12(rgba: &[u8], w: usize, h: usize, out: &mut [u8]) {
    let (y, uv) = out.split_at_mut(w * h);
    for row in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let mut sum = [0i32; 3];
            for k in [
                row * w + x,
                row * w + x + 1,
                (row + 1) * w + x,
                (row + 1) * w + x + 1,
            ] {
                let r = i32::from(rgba[k * 4]);
                let g = i32::from(rgba[k * 4 + 1]);
                let b = i32::from(rgba[k * 4 + 2]);
                y[k] = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
                sum[0] += r;
                sum[1] += g;
                sum[2] += b;
            }
            let [r, g, b] = sum;
            let i = row / 2 * w + x;
            uv[i] = (((-38 * r - 74 * g + 112 * b + 512) >> 10) + 128) as u8;
            uv[i + 1] = (((112 * r - 94 * g - 18 * b + 512) >> 10) + 128) as u8;
        }
    }
}

fn annex_b(data: &[u8]) -> Result<Vec<&[u8]>> {
    let mut units = Vec::new();
    let mut start = None;
    let mut zeros = 0;
    for (i, &byte) in data.iter().enumerate() {
        if byte == 0 {
            zeros += 1;
            continue;
        }
        if byte == 1 && zeros >= 2 {
            if let Some(s) = start
                && i - zeros > s
            {
                units.push(&data[s..i - zeros]);
            }
            start = Some(i + 1);
        }
        zeros = 0;
    }
    if let Some(s) = start
        && data.len() - zeros > s
    {
        units.push(&data[s..data.len() - zeros]);
    }
    if units.is_empty() {
        return Err("expected Annex B H.264 access unit".into());
    }
    Ok(units)
}
fn avc_header(data: &[u8]) -> Result<Bytes> {
    let nals = annex_b(data)?;
    let sps = *nals
        .iter()
        .find(|n| n[0] & 31 == 7 && n.len() >= 4)
        .ok_or("missing H.264 SPS")?;
    let pps = *nals
        .iter()
        .find(|n| n[0] & 31 == 8)
        .ok_or("missing H.264 PPS")?;
    let mut out = vec![0x17, 0, 0, 0, 0, 1, sps[1], sps[2], sps[3], 0xff, 0xe1];
    out.extend(u16::try_from(sps.len())?.to_be_bytes());
    out.extend(sps);
    out.push(1);
    out.extend(u16::try_from(pps.len())?.to_be_bytes());
    out.extend(pps);
    Ok(out.into())
}
fn avc_frame(data: &[u8]) -> Result<Bytes> {
    let nals = annex_b(data)?;
    let idr = nals.iter().any(|n| n[0] & 31 == 5);
    let mut flv = vec![if idr { 0x17 } else { 0x27 }, 1, 0, 0, 0];
    for nal in nals {
        flv.extend(u32::try_from(nal.len())?.to_be_bytes());
        flv.extend(nal);
    }
    Ok(flv.into())
}

pub fn encoders() -> Result<Vec<Encoder>> {
    let _runtime = Runtime::start()?;
    Ok(catalog::list()?.into_iter().map(|e| e.choice).collect())
}

pub struct VideoEncoder {
    samples: u64,
    video: Transform,
    header: Bytes,
    w: usize,
    h: usize,
    nv12: Vec<u8>,
    video_sample: u64,
    // Drop COM transforms before terminating the runtime.
    _runtime: Runtime,
}
impl VideoEncoder {
    pub fn new(w: u32, h: u32, profile: &Profile) -> Result<Self> {
        profile.validate()?;
        if w.min(h) < 16
            || w.max(h) > 1920
            || w.min(h) > 1080
            || !w.is_multiple_of(2)
            || !h.is_multiple_of(2)
        {
            return Err("unsupported video dimensions".into());
        }
        let runtime = Runtime::start()?;
        let selected = profile.encoder.as_deref().map(catalog::find).transpose()?;
        let mut video = Transform::configure(
            &CMSH264EncoderMFT,
            selected,
            &video_type(&MFVideoFormat_NV12, w, h, profile)?,
            &video_type(&MFVideoFormat_H264, w, h, profile)?,
            Some(profile.rate.fps()),
        )
        .map_err(|e| format!("H.264 encoder: {e}"))?;
        let samples = profile.rate.samples() as u64;
        let mut nv12 = vec![128; (w * h * 3 / 2) as usize];
        nv12[..(w * h) as usize].fill(16);
        // Some drivers only provide SPS/PPS with the first output sample.
        // Flush all priming samples before allowing a programme frame through.
        let header = if video.events.is_some() {
            let packets = video.push(&nv12, 0, samples)?;
            let (_, data) = packets
                .first()
                .ok_or("hardware encoder returned no headers")?;
            let config = avc_header(data)
                .or_else(|_| avc_header(&video.header(&MF_MT_MPEG_SEQUENCE_HEADER)?))?;
            video
                .events
                .as_mut()
                .ok_or("missing hardware event queue")?
                .restart(&video.mft)?;
            config
        } else {
            avc_header(&video.header(&MF_MT_MPEG_SEQUENCE_HEADER)?)?
        };
        Ok(Self {
            samples,
            header,
            video,
            w: w as usize,
            h: h as usize,
            nv12,
            video_sample: 0,
            _runtime: runtime,
        })
    }
    pub fn header(&self) -> Result<Message> {
        Ok(Message::Video(0, self.header.clone()))
    }
    pub fn hardware_selected(profile: &Profile) -> Result<bool> {
        let Some(id) = profile.encoder.as_deref() else {
            return Ok(false);
        };
        let _runtime = Runtime::start()?;
        Ok(catalog::find(id)?.hardware)
    }
    // After a gap, the next frame belongs to the current programme time, even
    // if this is a fresh hardware instance. Never replay the missed interval.
    pub fn hardware_frame(
        &mut self,
        rgba: &[u8],
        sample: u64,
        refresh: bool,
    ) -> Result<Vec<Message>> {
        let first = self.video_sample == 0;
        if !self.hardware() || sample < self.video_sample {
            return Err("invalid hardware clock".into());
        }
        if (first || refresh) && sample != 0 {
            self.request_keyframe();
        }
        self.video_sample = sample;
        let packets = self.frame(rgba)?;
        if first && !matches!(packets.first(),Some(Message::Video(_,p)) if p.starts_with(&[0x17,1]))
        {
            return Err("硬件重启后没有输出关键帧".into());
        }
        Ok(packets)
    }
    pub fn hardware(&self) -> bool {
        self.video.events.is_some()
    }
    pub fn request_keyframe(&mut self) {
        // Optional per MFT. Always classify the output by its NALs and
        // fall back to the periodic GOP if this encoder rejects a request.
        if let Ok(codec) = self.video.mft.cast::<ICodecAPI>() {
            let _ =
                unsafe { codec.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32)) };
        }
    }
    /// A recovered encoder resumes on the programme clock. A gap skips
    /// samples instead of presenting the next picture at a past timestamp.
    pub fn frame_at(&mut self, rgba: &[u8], at: u64, key: bool) -> Result<Vec<Message>> {
        if at < self.video_sample {
            return Err("video clock moved backwards".into());
        }
        if key || at != self.video_sample {
            self.request_keyframe();
        }
        self.video_sample = at;
        self.frame(rgba)
    }
    pub fn frame(&mut self, rgba: &[u8]) -> Result<Vec<Message>> {
        if rgba.len() != 4 * self.w * self.h {
            return Err(io::Error::other("invalid programme frame size").into());
        }
        if self.video_sample == 0 && self.video.events.is_some() {
            self.request_keyframe();
        }
        rgba_nv12(rgba, self.w, self.h, &mut self.nv12);
        let mut packets = vec![];
        for (ts, data) in self
            .video
            .push(&self.nv12, self.video_sample, self.samples)?
        {
            let frame = avc_frame(&data)?;
            if self.video.events.is_some() {
                if ts != (hns(self.video_sample) / 10_000) as u32 {
                    return Err("硬件视频时间戳偏离节目时钟".into());
                }
                if self.video_sample == 0 && !frame.starts_with(&[0x17, 1]) {
                    return Err("硬件编码器没有从关键帧开始输出".into());
                }
            }
            packets.push(Message::Video(ts, frame));
        }
        self.video_sample += self.samples;
        Ok(packets)
    }
}

pub struct AudioEncoder {
    audio: Transform,
    pub(super) pcm: Vec<i16>,
    pub(super) audio_sample: u64,
    _runtime: Runtime,
}

impl AudioEncoder {
    pub fn new() -> Result<Self> {
        let runtime = Runtime::start()?;
        let audio = Transform::configure(
            &AACMFTEncoder,
            None,
            &audio_type(&MFAudioFormat_PCM)?,
            &audio_type(&MFAudioFormat_AAC)?,
            None,
        )
        .map_err(|e| format!("AAC encoder: {e}"))?;
        Ok(Self {
            audio,
            pcm: Vec::new(),
            audio_sample: 0,
            _runtime: runtime,
        })
    }
    pub fn header(&self) -> Result<Message> {
        let info = self.audio.header(&MF_MT_USER_DATA)?;
        let asc = info
            .get(12..)
            .filter(|v| v.len() >= 2)
            .ok_or("missing AAC AudioSpecificConfig")?;
        let mut bytes = vec![0xaf, 0];
        bytes.extend(asc);
        Ok(Message::Audio(0, bytes.into()))
    }
    pub fn frame(&mut self, pcm: &[i16]) -> Result<Vec<Message>> {
        if !matches!(pcm.len(), 1600 | 1920) {
            return Err(io::Error::other("invalid programme audio block").into());
        }
        let mut packets = vec![];
        self.pcm.extend_from_slice(pcm);
        for chunk in self.pcm.as_chunks::<1024>().0 {
            let mut bytes = [0u8; 2048];
            for (i, s) in chunk.iter().enumerate() {
                bytes[i * 2..i * 2 + 2].copy_from_slice(&s.to_le_bytes());
            }
            for (ts, data) in self.audio.push(&bytes, self.audio_sample, 1024)? {
                let mut flv = vec![0xaf, 1];
                flv.extend(data);
                packets.push(Message::Audio(ts, flv.into()));
            }
            self.audio_sample += 1024;
        }
        self.pcm.drain(..self.pcm.len() / 1024 * 1024);
        Ok(packets)
    }
}

//! AVFoundation track readers for verified, local library assets. Each reader
//! lives exclusively on one decoder thread. Retain at most one pending sample
//! per track; the programme queues only copied RGBA and PCM data.
use super::{Result, argb::Orientation, decoder::mono};
use image::RgbaImage;
use objc2::{
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_av_foundation::{
    AVAssetReader, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetReferenceRestrictions,
    AVMediaTypeAudio, AVMediaTypeVideo, AVURLAsset, AVURLAssetPreferPreciseDurationAndTimingKey,
    AVURLAssetReferenceRestrictionsKey,
};
use objc2_avf_audio::{
    AVFormatIDKey, AVLinearPCMBitDepthKey, AVLinearPCMIsBigEndianKey, AVLinearPCMIsFloatKey,
    AVLinearPCMIsNonInterleaved,
};
use objc2_core_audio_types::{
    kAudioFormatFlagIsBigEndian, kAudioFormatFlagIsFloat, kAudioFormatFlagIsNonInterleaved,
    kAudioFormatFlagIsSignedInteger, kAudioFormatLinearPCM,
};
use objc2_core_media::{
    CMAudioFormatDescriptionGetStreamBasicDescription, CMSampleBuffer, CMTime, CMTimeFlags,
};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetDataSize, CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32ARGB,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
use std::{path::Path, ptr::NonNull, sync::Arc};

const FAILED: &str = "Mac 媒体解码失败，请检查素材和系统解码器";
const BAD_TIME: &str = "媒体时间戳无效";
pub(super) const VIDEO: bool = true;
pub(super) const AUDIO: bool = false;
pub(super) type Sample = Retained<CMSampleBuffer>;
type Settings = Retained<NSDictionary<NSString, AnyObject>>;
fn time(t: CMTime) -> Result<i64> {
    let valid = t.flags.contains(CMTimeFlags::Valid)
        && !t.flags.intersects(CMTimeFlags::ImpliedValueFlagsMask);
    if !valid || t.timescale <= 0 || t.epoch != 0 {
        return Err(BAD_TIME);
    }
    let scale = i128::from(t.timescale);
    let n = (i128::from(t.value) * 48000 + scale / 2).div_euclid(scale);
    i64::try_from(n).map_err(|_| BAD_TIME)
}
fn options() -> Settings {
    let exact = NSNumber::numberWithBool(true);
    let local = NSNumber::numberWithUnsignedInteger(AVAssetReferenceRestrictions::ForbidAll.0);
    // Forbid references to other files as well as to network media.
    unsafe {
        NSDictionary::from_slices(
            &[
                AVURLAssetPreferPreciseDurationAndTimingKey,
                AVURLAssetReferenceRestrictionsKey,
            ],
            &[&exact, &local],
        )
    }
}
fn settings(video: bool) -> Result<Settings> {
    // Constants are framework-owned NSStrings. CV's CFString keys toll-free
    // bridge to NSString. Values are NSNumbers as required by AVAssetReader.
    unsafe {
        if video {
            let fmt = NSNumber::numberWithUnsignedInt(kCVPixelFormatType_32ARGB);
            let key: &NSString = kCVPixelBufferPixelFormatTypeKey.as_ref();
            Ok(NSDictionary::from_slices(&[key], &[&fmt]))
        } else {
            let fmt = NSNumber::numberWithUnsignedInt(kAudioFormatLinearPCM);
            let bits = NSNumber::numberWithUnsignedInt(16);
            let no = NSNumber::numberWithBool(false);
            Ok(NSDictionary::from_slices(
                &[
                    AVFormatIDKey.ok_or(FAILED)?,
                    AVLinearPCMBitDepthKey.ok_or(FAILED)?,
                    AVLinearPCMIsBigEndianKey.ok_or(FAILED)?,
                    AVLinearPCMIsFloatKey.ok_or(FAILED)?,
                    AVLinearPCMIsNonInterleaved.ok_or(FAILED)?,
                ],
                &[&fmt, &bits, &no, &no, &no],
            ))
        }
    }
}

pub(super) struct Reader {
    reader: Retained<AVAssetReader>,
    output: Retained<AVAssetReaderTrackOutput>,
    duration: u64,
    orientation: Option<Orientation>,
    ended: bool,
}
impl Drop for Reader {
    fn drop(&mut self) {
        autoreleasepool(|_| unsafe {
            if self.reader.status() == AVAssetReaderStatus::Reading {
                self.reader.cancelReading()
            }
        });
    }
}
impl Reader {
    pub(super) fn open(path: &Path, video: bool) -> Result<Option<Self>> {
        Self::open_at(path, video, 0)
    }
    pub(super) fn open_at(path: &Path, video: bool, at: u64) -> Result<Option<Self>> {
        let path = path.canonicalize().map_err(|_| "找不到本地媒体文件")?;
        if !path.is_file() {
            return Err("请选择本地媒体文件");
        }
        // Only synchronous local reads on a dedicated worker, never on the
        // NSApplication thread. Each retained object outlives its pool.
        autoreleasepool(|_| unsafe {
            let url = NSURL::from_path(&path, false, None).ok_or("无法读取本地媒体路径")?;
            let asset = AVURLAsset::URLAssetWithURL_options(&url, Some(&options()));
            let kind = if video {
                AVMediaTypeVideo
            } else {
                AVMediaTypeAudio
            }
            .ok_or(FAILED)?;
            let tracks = asset.tracks();
            let Some(track) = (0..tracks.count())
                .map(|i| tracks.objectAtIndex(i))
                .find(|track| track.mediaType().isEqualToString(kind))
            else {
                return Ok(None);
            };
            let orientation = if video {
                let size = track.naturalSize();
                if !(1.0..=4096.).contains(&size.width)
                    || !(1.0..=4096.).contains(&size.height)
                    || size.width * size.height > 4096. * 2160.
                {
                    return Err("视频尺寸超出范围");
                }
                let m = track.preferredTransform();
                Some(Orientation::new([m.a, m.b, m.c, m.d])?)
            } else {
                None
            };
            let duration = time(asset.duration())?;
            if duration <= 0 || duration > i64::MAX - 48000 {
                return Err("媒体时长无效");
            }
            let reader = AVAssetReader::assetReaderWithAsset_error(&asset).map_err(|_| FAILED)?;
            let format = settings(video)?;
            let output = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(
                &track,
                Some(&format),
            );
            output.setAlwaysCopiesSampleData(false);
            if !reader.canAddOutput(&output) {
                return Err("无法读取指定媒体轨道");
            }
            reader.addOutput(&output);
            if at > 0 {
                let start = i64::try_from(at).map_err(|_| BAD_TIME)?;
                if start >= duration {
                    return Err("定位超出录像时长");
                }
                let ticks = |value| CMTime {
                    value,
                    timescale: 48000,
                    flags: CMTimeFlags::Valid,
                    epoch: 0,
                };
                reader.setTimeRange(objc2_core_media::CMTimeRange {
                    start: ticks(start),
                    duration: ticks(duration - start),
                });
            }
            if !reader.startReading() {
                return Err(FAILED);
            }
            Ok(Some(Self {
                reader,
                output,
                duration: duration as u64,
                orientation,
                ended: false,
            }))
        })
    }
    pub(super) fn duration(&self) -> Result<u64> {
        Ok(self.duration)
    }
    pub(super) fn next(&mut self) -> Result<Option<(i64, Sample)>> {
        if self.ended {
            return Ok(None);
        }
        for _ in 0..128 {
            // Each output belongs to one started reader. A nil result can
            // signal failure, not just the end of valid local data.
            let sample = autoreleasepool(|_| unsafe { self.output.copyNextSampleBuffer() });
            let Some(sample) = sample else {
                self.ended = true;
                return if unsafe { self.reader.status() } == AVAssetReaderStatus::Completed {
                    Ok(None)
                } else {
                    Err(FAILED)
                };
            };
            if unsafe { sample.num_samples() } == 0 {
                continue;
            }
            let pts = time(unsafe { sample.presentation_time_stamp() })?;
            return Ok(Some((pts, sample)));
        }
        Err("媒体连续返回空数据")
    }
    pub(super) fn rgba(&self, sample: &Sample, edge: u32) -> Result<Arc<RgbaImage>> {
        let orientation = self.orientation.ok_or(FAILED)?;
        let buffer = unsafe { sample.image_buffer() }.ok_or(FAILED)?;
        let (w, h) = (
            CVPixelBufferGetWidth(&buffer),
            CVPixelBufferGetHeight(&buffer),
        );
        if CVPixelBufferGetPixelFormatType(&buffer) != kCVPixelFormatType_32ARGB {
            return Err("不支持的视频像素格式");
        }
        let flags = CVPixelBufferLockFlags::ReadOnly;
        if unsafe { CVPixelBufferLockBaseAddress(&buffer, flags) } != 0 {
            return Err("无法锁定视频帧");
        }
        struct Unlock<'a>(&'a CVPixelBuffer);
        impl Drop for Unlock<'_> {
            fn drop(&mut self) {
                unsafe {
                    CVPixelBufferUnlockBaseAddress(self.0, CVPixelBufferLockFlags::ReadOnly);
                }
            }
        }
        let _guard = Unlock(&buffer);
        let pitch = CVPixelBufferGetBytesPerRow(&buffer);
        let len = pitch.checked_mul(h).ok_or(FAILED)?;
        let data = CVPixelBufferGetBaseAddress(&buffer);
        if data.is_null()
            || len == 0
            || len > 128 * 1024 * 1024
            || len > CVPixelBufferGetDataSize(&buffer)
        {
            return Err(FAILED);
        }
        // This is one locked, non-planar buffer. Only owned pixels are returned.
        let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), len) };
        orientation.render(bytes, w, h, pitch, edge)
    }
    pub(super) fn pcm(&self, sample: &Sample) -> Result<Vec<i16>> {
        if self.orientation.is_some() {
            return Err(FAILED);
        }
        let desc = unsafe { sample.format_description() }.ok_or(FAILED)?;
        let spec = unsafe { CMAudioFormatDescriptionGetStreamBasicDescription(&desc).as_ref() }
            .ok_or(FAILED)?;
        let channels = spec.mChannelsPerFrame as usize;
        let rate = spec.mSampleRate;
        let invalid = kAudioFormatFlagIsBigEndian
            | kAudioFormatFlagIsFloat
            | kAudioFormatFlagIsNonInterleaved;
        if spec.mFormatID != kAudioFormatLinearPCM
            || spec.mBitsPerChannel != 16
            || spec.mFormatFlags & invalid != 0
            || spec.mFormatFlags & kAudioFormatFlagIsSignedInteger == 0
            || !(1..=16).contains(&channels)
            || spec.mBytesPerFrame as usize != channels * 2
            || !(8000.0..=192000.0).contains(&rate)
            || rate.fract() != 0.
        {
            return Err("不支持此媒体音轨格式");
        }
        let buffer = unsafe { sample.data_buffer() }.ok_or(FAILED)?;
        let len = unsafe { buffer.data_length() };
        if len == 0 || len > rate as usize * channels * 8 {
            return Err("音频块长度无效");
        }
        let mut bytes = vec![0u8; len];
        // Core Media can split a block into discontiguous pieces.
        let dest = NonNull::new(bytes.as_mut_ptr().cast()).ok_or(FAILED)?;
        if unsafe { buffer.copy_data_bytes(0, len, dest) } != 0 {
            return Err(FAILED);
        }
        mono(&bytes, rate as usize, channels)
    }
}

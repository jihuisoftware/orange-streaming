//! Synchronous Media Foundation readers. All COM objects stay on the decoder
//! thread, never in the UI or the live encoder. Convert both PTS domains to 48 kHz.
use super::Result;
mod still;
use ::windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::Com::{
            COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize,
            StructuredStorage::{PropVariantClear, PropVariantToUInt64},
        },
    },
    core::HSTRING,
};
use image::RgbaImage;
use std::{path::Path, sync::Arc};

pub(super) const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
pub(super) const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const FAILED: &str = "媒体解码失败，请检查文件和系统解码器";
const RATE: i64 = 48000;
fn samples(pts: i64) -> i64 {
    ((i128::from(pts) * i128::from(RATE) + 5_000_000).div_euclid(10_000_000)) as i64
}

pub struct Runtime;
impl Runtime {
    pub fn start() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(|_| FAILED)?;
            if MFStartup(MF_VERSION, MFSTARTUP_FULL).is_err() {
                CoUninitialize();
                return Err(FAILED);
            }
        }
        Ok(Self)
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

// Media Foundation treats a verbatim disk path as a URL on some Windows
// versions. Use a DOS path only if it resolves to this exact local file.
// Keep UNC paths, device names and ambiguous spellings untouched.
fn reader_path(path: &Path) -> &Path {
    use std::path::{Component, Prefix};
    if let Some(plain) = path
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .map(Path::new)
        && plain.is_absolute()
        && matches!(plain.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        && plain.canonicalize().is_ok_and(|p| p == path)
    {
        return plain;
    }
    path
}

// Media Foundation's URL resolver can reject a valid local path at
// MAX_PATH, including a short profile plus a generated content digest.
// Keep short-path behaviour, but let the native file stream handle long
// paths and failed local URL opens. Never shorten, copy or rename a source.
fn source_reader(path: &Path, attrs: &IMFAttributes) -> Result<IMFSourceReader> {
    use std::os::windows::ffi::OsStrExt;
    let absolute = std::path::absolute(path).map_err(|_| "Windows 无法打开此媒体文件")?;
    // SAFETY: the path strings and attribute store live through each call.
    // The resulting source reader owns its media source and byte stream.
    unsafe {
        if absolute.as_os_str().encode_wide().count() < 260
            && let Ok(reader) =
                MFCreateSourceReaderFromURL(&HSTRING::from(reader_path(path).as_os_str()), attrs)
        {
            return Ok(reader);
        }
        let full = path
            .canonicalize()
            .map_err(|_| "Windows 无法打开此媒体文件")?;
        let stream = MFCreateFile(
            MF_ACCESSMODE_READ,
            MF_OPENMODE_FAIL_IF_NOT_EXIST,
            MF_FILEFLAGS_NONE,
            &HSTRING::from(full.as_os_str()),
        )
        .map_err(|_| "Windows 无法打开本地媒体流")?;
        MFCreateSourceReaderFromByteStream(&stream, attrs).map_err(|_| "Windows 无法读取本地媒体流")
    }
}

pub(super) type Sample = IMFSample;
pub(super) struct Reader {
    source: IMFSourceReader,
    original: Option<(usize, usize)>,
    index: u32,
    ended: bool,
}
impl Reader {
    pub(super) fn open(path: &Path, index: u32) -> Result<Option<Self>> {
        Self::open_at(path, index, 0)
    }
    pub(super) fn open_at(path: &Path, index: u32, at: u64) -> Result<Option<Self>> {
        Self::open_format(path, index, at, false)
    }
    fn open_format(path: &Path, index: u32, at: u64, nv12: bool) -> Result<Option<Self>> {
        unsafe {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 2).map_err(|_| FAILED)?;
            let attrs = attrs.ok_or(FAILED)?;
            if index == VIDEO && !nv12 {
                attrs
                    .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
                    .map_err(|_| FAILED)?;
            }
            let source = source_reader(path, &attrs)?;
            let original = match source.GetNativeMediaType(index, 0) {
                Err(e)
                    if e.code() == MF_E_INVALIDSTREAMNUMBER || e.code() == MF_E_NO_MORE_TYPES =>
                {
                    return Ok(None);
                }
                Err(_) => return Err(FAILED),
                Ok(native) if index == VIDEO => Some(video_size(&native)?),
                _ => None,
            };
            source
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(|_| FAILED)?;
            source.SetStreamSelection(index, true).map_err(|_| FAILED)?;
            let ty = MFCreateMediaType().map_err(|_| FAILED)?;
            let (major, sub) = if index == VIDEO {
                (
                    MFMediaType_Video,
                    if nv12 {
                        MFVideoFormat_NV12
                    } else {
                        MFVideoFormat_RGB32
                    },
                )
            } else {
                (MFMediaType_Audio, MFAudioFormat_PCM)
            };
            ty.SetGUID(&MF_MT_MAJOR_TYPE, &major).map_err(|_| FAILED)?;
            ty.SetGUID(&MF_MT_SUBTYPE, &sub).map_err(|_| FAILED)?;
            if index == AUDIO {
                ty.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)
                    .map_err(|_| FAILED)?;
            }
            source
                .SetCurrentMediaType(index, None, &ty)
                .map_err(|_| FAILED)?;
            if at > 0 {
                // The source may start at an earlier keyframe. The shared
                // decoder advances both streams by their original PTS.
                let ticks =
                    i64::try_from(u128::from(at) * 10_000_000 / 48000).map_err(|_| FAILED)?;
                let position =
                    ::windows::Win32::System::Com::StructuredStorage::PROPVARIANT::from(ticks);
                source
                    .SetCurrentPosition(&::windows::core::GUID::zeroed(), &position)
                    .map_err(|_| "Windows 无法定位到指定录像时间")?;
            }
            Ok(Some(Self {
                source,
                original,
                index,
                ended: false,
            }))
        }
    }
    pub(super) fn duration(&self) -> Result<u64> {
        unsafe {
            let mut value = self
                .source
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .map_err(|_| "无法读取媒体时长")?;
            let length = PropVariantToUInt64(&value);
            let _ = PropVariantClear(&mut value);
            let duration = samples(i64::try_from(length.map_err(|_| FAILED)?).map_err(|_| FAILED)?);
            if duration <= 0 {
                return Err("媒体时长无效");
            }
            Ok(duration as u64)
        }
    }
    pub(super) fn next(&mut self) -> Result<Option<(i64, IMFSample)>> {
        for _ in 0..128 {
            if self.ended {
                return Ok(None);
            }
            let (mut flags, mut pts, mut sample) = (0, 0, None);
            unsafe {
                self.source.ReadSample(
                    self.index,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut pts),
                    Some(&mut sample),
                )
            }
            .map_err(|_| FAILED)?;
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(FAILED);
            }
            self.ended = flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
            if let Some(sample) = sample {
                return Ok(Some((samples(pts), sample)));
            }
        }
        Err("媒体连续返回空数据")
    }
    fn format(&self) -> Result<IMFMediaType> {
        unsafe { self.source.GetCurrentMediaType(self.index) }.map_err(|_| FAILED)
    }
}

fn bytes<T>(sample: &IMFSample, read: impl FnOnce(&[u8]) -> Result<T>) -> Result<T> {
    let buffer = unsafe { sample.ConvertToContiguousBuffer() }.map_err(|_| FAILED)?;
    let (mut ptr, mut len) = (std::ptr::null_mut(), 0);
    unsafe { buffer.Lock(&mut ptr, None, Some(&mut len)) }.map_err(|_| FAILED)?;
    let result = if ptr.is_null() || len == 0 || len > 128 * 1024 * 1024 {
        Err(FAILED)
    } else {
        // The slice is scoped to the lock. Neither the pointer nor the COM
        // sample escapes into the frame queue.
        read(unsafe { std::slice::from_raw_parts(ptr, len as usize) })
    };
    unsafe { buffer.Unlock() }.map_err(|_| FAILED)?;
    result
}
fn video_size(ty: &IMFMediaType) -> Result<(usize, usize)> {
    let packed = unsafe { ty.GetUINT64(&MF_MT_FRAME_SIZE) }.map_err(|_| FAILED)?;
    let (w, h) = ((packed >> 32) as usize, packed as u32 as usize);
    if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h > 4096 * 2160 {
        return Err("视频尺寸超出范围");
    }
    Ok((w, h))
}

// H.264 decoders can allocate macroblock-aligned rows outside the display
// aperture. Keep the storage dimensions for addressing bottom-up RGB frames.
fn aperture(
    ty: &IMFMediaType,
    storage: (usize, usize),
    original: Option<(usize, usize)>,
) -> (usize, usize, usize, usize) {
    let (sw, sh) = storage;
    for key in [&MF_MT_MINIMUM_DISPLAY_APERTURE, &MF_MT_GEOMETRIC_APERTURE] {
        let mut area = [0; 16];
        let mut size = 0;
        if unsafe { ty.GetBlob(key, &mut area, Some(&mut size)) }.is_err() || size != 16 {
            continue;
        }
        let x = i16::from_le_bytes([area[2], area[3]]) as usize;
        let y = i16::from_le_bytes([area[6], area[7]]) as usize;
        let w = u32::from_le_bytes(area[8..12].try_into().unwrap()) as usize;
        let h = u32::from_le_bytes(area[12..16].try_into().unwrap()) as usize;
        if w > 0
            && h > 0
            && x.saturating_add(w) <= sw
            && y.saturating_add(h) <= sh
            && (w, h) != storage
        {
            return (x, y, w, h);
        }
    }
    if let Some((w, h)) = original
        && sw >= w
        && sh >= h
        && sw - w < 16
        && sh - h < 16
    {
        return (0, 0, w, h);
    }
    (0, 0, sw, sh)
}
fn rgba(
    ty: &IMFMediaType,
    sample: &IMFSample,
    original: Option<(usize, usize)>,
    max_edge: u32,
) -> Result<Arc<RgbaImage>> {
    let (sw, sh) = video_size(ty)?;
    let (x0, y0, w, h) = aperture(ty, (sw, sh), original);
    if unsafe { ty.GetGUID(&MF_MT_SUBTYPE) }.ok() != Some(MFVideoFormat_RGB32) {
        return Err(FAILED);
    }
    let stride = unsafe { ty.GetUINT32(&MF_MT_DEFAULT_STRIDE) }
        .map(|n| n as i32)
        .unwrap_or(-((4 * sw) as i32));
    let pitch = stride.unsigned_abs() as usize;
    let scale = (f64::from(max_edge) / w.max(h) as f64).min(1.);
    let (ow, oh) = (
        ((w as f64 * scale).round() as usize).max(1),
        ((h as f64 * scale).round() as usize).max(1),
    );
    bytes(sample, |data| {
        if pitch < sw * 4 || pitch > 65536 || (sh - 1) * pitch + sw * 4 > data.len() {
            return Err("视频帧行跨度不完整");
        }
        let mut image = RgbaImage::new(ow as u32, oh as u32);
        for (y, line) in image.as_mut().chunks_exact_mut(ow * 4).enumerate() {
            let row = y0 + y * h / oh;
            let start = (if stride < 0 { sh - 1 - row } else { row }) * pitch + x0 * 4;
            let pixels = data[start..start + w * 4].as_chunks::<4>().0;
            for (x, dst) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let c = pixels[x * w / ow];
                *dst = [c[2], c[1], c[0], 255];
            }
        }
        Ok(Arc::new(image))
    })
}

impl Reader {
    pub(super) fn rgba(&self, sample: &Sample, edge: u32) -> Result<Arc<RgbaImage>> {
        rgba(&self.format()?, sample, self.original, edge)
    }
    pub(super) fn pcm(&self, sample: &Sample) -> Result<Vec<i16>> {
        let ty = self.format()?;
        let get = |key| unsafe { ty.GetUINT32(key) }.map_err(|_| FAILED);
        let rate = get(&MF_MT_AUDIO_SAMPLES_PER_SECOND)? as usize;
        let channels = get(&MF_MT_AUDIO_NUM_CHANNELS)? as usize;
        if get(&MF_MT_AUDIO_BITS_PER_SAMPLE)? != 16
            || unsafe { ty.GetGUID(&MF_MT_SUBTYPE) }.ok() != Some(MFAudioFormat_PCM)
        {
            return Err("不支持此媒体音轨格式");
        }
        bytes(sample, |src| super::decoder::mono(src, rate, channels))
    }
}

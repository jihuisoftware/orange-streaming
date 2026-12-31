//! A dedicated STA owns the video-only MediaCapture session and frame reader.
//! Device identities come from the operator's selection, never a default camera.
use super::{Apartment, Choice, Latest, Result, Target};
use image::RgbaImage;
use std::{
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use windows::{
    Graphics::Imaging::{BitmapBufferAccessMode, BitmapPixelFormat, BitmapSize, SoftwareBitmap},
    Media::{
        Capture::{
            Frames::{
                MediaFrameReader, MediaFrameReaderAcquisitionMode, MediaFrameReaderStartStatus,
                MediaFrameSourceGroup, MediaFrameSourceKind,
            },
            MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference,
            MediaCaptureSharingMode, MediaStreamType, StreamingCaptureMode,
        },
        MediaProperties::MediaEncodingSubtypes,
    },
    Win32::{
        System::WinRT::{IMemoryBufferByteAccess, RO_INIT_SINGLETHREADED, RoInitialize},
        UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
        },
    },
    core::{HSTRING, Interface},
};
use windows_future::{AsyncStatus, IAsyncInfo};

fn enter() -> Result<Apartment> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.map_err(|_| "摄像头线程初始化失败")?;
    Ok(Apartment)
}

fn pump() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn wait(op: &impl Interface, alive: impl Fn() -> bool) -> Result<()> {
    let info: IAsyncInfo = op.cast().map_err(|_| "无法查询摄像头状态")?;
    let deadline = Instant::now() + Duration::from_secs(8);
    while info.Status().map_err(|_| "摄像头状态不可用")? == AsyncStatus::Started {
        if !alive() || Instant::now() >= deadline {
            let _ = info.Cancel();
            return Err("摄像头初始化超时或已取消");
        }
        pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

pub(super) fn choices() -> Result<Vec<Choice>> {
    let _apt = enter()?;
    let job = MediaFrameSourceGroup::FindAllAsync().map_err(|_| "无法列出摄像头")?;
    wait(&job, || true)?;
    let list = job
        .GetResults()
        .map_err(|_| "无法读取摄像头列表，请检查权限")?;
    let mut out = Vec::new();
    for n in 0..list.Size().unwrap_or(0) {
        let Ok(group) = list.GetAt(n) else { continue };
        let (Ok(name), Ok(id), Ok(streams)) =
            (group.DisplayName(), group.Id(), group.SourceInfos())
        else {
            continue;
        };
        for i in 0..streams.Size().unwrap_or(0) {
            let Ok(info) = streams.GetAt(i) else { continue };
            if info.SourceKind().ok() != Some(MediaFrameSourceKind::Color) {
                continue;
            }
            let label = match info.MediaStreamType().ok() {
                Some(MediaStreamType::VideoPreview) => "预览",
                Some(MediaStreamType::VideoRecord) => "录像",
                _ => continue,
            };
            let Ok(stream) = info.Id() else { continue };
            out.push(Choice {
                target: Target::Camera {
                    group: id.to_string_lossy(),
                    stream: stream.to_string_lossy(),
                    max_width: 1280,
                    fps: 25,
                },
                label: format!("{} · {label}", name.to_string_lossy()),
            });
        }
    }
    Ok(out)
}

fn output_size(w: u32, h: u32, limit: u16) -> Result<BitmapSize> {
    if w == 0 || h == 0 || w > 8192 || h > 8192 || !matches!(limit, 640 | 1280 | 1920) {
        return Err("摄像头输出尺寸无效");
    }
    let scale = (f64::from(limit) / f64::from(w))
        .min(1920. / f64::from(h))
        .min(1.);
    let even = |value: u32| ((f64::from(value) * scale).round() as u32 & !1).max(2);
    Ok(BitmapSize {
        Width: even(w),
        Height: even(h),
    })
}

struct Camera(MediaCapture);
impl Drop for Camera {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
struct Reader(MediaFrameReader);
impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}

pub(super) fn capture(
    group: &str,
    stream: &str,
    limit: u16,
    fps: u8,
    weak: &Weak<Mutex<Latest>>,
) -> Result<()> {
    let _apt = enter()?;
    let alive = || weak.strong_count() != 0;
    if !matches!(fps, 15 | 25 | 30) || group.is_empty() || stream.is_empty() {
        return Err("请选择有效摄像头");
    }
    let job = MediaFrameSourceGroup::FromIdAsync(&HSTRING::from(group))
        .map_err(|_| "找不到指定摄像头")?;
    wait(&job, alive)?;
    let device = job.GetResults().map_err(|_| "摄像头已断开，请重选")?;
    if device.Id().map_err(|_| "无法检查摄像头标识")? != group {
        return Err("摄像头已更换，请重选");
    }
    let settings = MediaCaptureInitializationSettings::new().map_err(|_| "无法设置摄像头")?;
    settings
        .SetStreamingCaptureMode(StreamingCaptureMode::Video)
        .and_then(|_| settings.SetSourceGroup(&device))
        .and_then(|_| settings.SetSharingMode(MediaCaptureSharingMode::SharedReadOnly))
        .and_then(|_| settings.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu))
        .map_err(|_| "该摄像头不支持共享画面采集")?;
    if !alive() {
        return Ok(());
    }
    let camera = Camera(MediaCapture::new().map_err(|_| "系统摄像头服务不可用")?);
    let init = camera
        .0
        .InitializeWithSettingsAsync(&settings)
        .map_err(|_| "无法打开摄像头，请检查隐私权限")?;
    wait(&init, alive)?;
    init.GetResults()
        .map_err(|_| "摄像头无法启动，请检查系统权限或其他应用占用")?;
    let source = camera
        .0
        .FrameSources()
        .and_then(|list| list.Lookup(&HSTRING::from(stream)))
        .map_err(|_| "指定视频流不可用，请重新选择摄像头")?;
    if source.Info().and_then(|i| i.SourceKind()).ok() != Some(MediaFrameSourceKind::Color) {
        return Err("所选来源不是彩色视频流");
    }
    let format = source
        .CurrentFormat()
        .and_then(|f| f.VideoFormat())
        .map_err(|_| "无法获取视频格式")?;
    let size = output_size(
        format.Width().unwrap_or(0),
        format.Height().unwrap_or(0),
        limit,
    )?;
    let subtype = MediaEncodingSubtypes::Bgra8().map_err(|_| "摄像头不支持 BGRA8")?;
    let create = camera
        .0
        .CreateFrameReaderWithSubtypeAndSizeAsync(&source, &subtype, size)
        .map_err(|_| "无法创建摄像头帧读取器")?;
    wait(&create, alive)?;
    let reader = Reader(
        create
            .GetResults()
            .map_err(|_| "摄像头不支持所选尺寸或像素格式")?,
    );
    reader
        .0
        .SetAcquisitionMode(MediaFrameReaderAcquisitionMode::Realtime)
        .map_err(|_| "无法启用实时取帧")?;
    let start = reader.0.StartAsync().map_err(|_| "摄像头启动失败")?;
    wait(&start, alive)?;
    if start.GetResults().ok() != Some(MediaFrameReaderStartStatus::Success) {
        return Err("无法开始取帧，请检查设备是否忙碌");
    }
    let interval = Duration::from_secs_f64(1. / f64::from(fps));
    let mut last = None;
    let mut received = Instant::now();
    while alive() {
        let at = Instant::now();
        pump();
        if received.elapsed() > Duration::from_secs(5) {
            return Err("摄像头长时间无画面，请检查设备后重选");
        }
        let frame = match reader.0.TryAcquireLatestFrame() {
            Ok(frame) => frame,
            Err(e) if e.code() == windows::core::Error::empty().code() => {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            Err(_) => return Err("摄像头已断开，请重选"),
        };
        let time = frame
            .SystemRelativeTime()
            .and_then(|v| v.Value())
            .ok()
            .map(|v| v.Duration);
        if time.is_none() || last.is_none_or(|stamp| time > Some(stamp)) {
            let bitmap = frame
                .VideoMediaFrame()
                .and_then(|video| video.SoftwareBitmap())
                .map_err(|_| "摄像头无法输出 CPU 图像")?;
            let image = copy_bitmap(&bitmap);
            let _ = bitmap.Close();
            let _ = frame.Close();
            let image = image?;
            received = Instant::now();
            last = time;
            if let Some(handle) = weak.upgrade() {
                let mut slot = handle.lock().unwrap();
                slot.instance
                    .get_or_insert_with(super::Latest::next_surface);
                slot.frame = Some(Arc::new(image));
                slot.problem = None;
                slot.heartbeat = Some(received);
            }
        } else {
            let _ = frame.Close();
        }
        std::thread::sleep(interval.saturating_sub(at.elapsed()));
    }
    Ok(())
}

fn copy_bitmap(bitmap: &SoftwareBitmap) -> Result<RgbaImage> {
    if bitmap.BitmapPixelFormat().ok() != Some(BitmapPixelFormat::Bgra8) {
        return Err("摄像头像素格式发生变化");
    }
    let lock = bitmap
        .LockBuffer(BitmapBufferAccessMode::Read)
        .map_err(|_| "无法锁定摄像头帧")?;
    let plane = lock
        .GetPlaneDescription(0)
        .map_err(|_| "摄像头平面不可用")?;
    let reference = lock.CreateReference().map_err(|_| "摄像头缓冲区不可用")?;
    let buffer: IMemoryBufferByteAccess = reference.cast().map_err(|_| "摄像头缓冲区不可读")?;
    let (mut ptr, mut len) = (std::ptr::null_mut(), 0);
    unsafe { buffer.GetBuffer(&mut ptr, &mut len) }.map_err(|_| "无法读出摄像头帧")?;
    if ptr.is_null()
        || len > 128 * 1024 * 1024
        || !(1..=1920).contains(&plane.Width)
        || !(1..=1920).contains(&plane.Height)
    {
        return Err("摄像头帧尺寸无效");
    }
    let (w, h) = (plane.Width as u32, plane.Height as u32);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for (row, dest) in pixels.chunks_exact_mut(w as usize * 4).enumerate() {
        let offset = i64::from(plane.StartIndex) + row as i64 * i64::from(plane.Stride);
        if offset < 0 || offset + dest.len() as i64 > i64::from(len) {
            return Err("摄像头行跨度无效");
        }
        // The read lock and reference outlive every borrowed row.
        let src = unsafe { std::slice::from_raw_parts(ptr.add(offset as usize), dest.len()) };
        for (pixel, bgra) in dest
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(src.as_chunks::<4>().0)
        {
            *pixel = [bgra[2], bgra[1], bgra[0], 255];
        }
    }
    let _ = reference.Close();
    let _ = lock.Close();
    RgbaImage::from_raw(w, h, pixels).ok_or("摄像头画面不完整")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "explicit one-time opt-in only: opens the only available camera briefly; statistics only"]
    fn camera_frame_statistics_once() {
        assert_eq!(std::env::var("ORANGE_TEST_CAMERA_ONCE").as_deref(), Ok("1"));
        let mut devices = choices().unwrap();
        assert_eq!(
            devices.len(),
            1,
            "choose a camera in the desktop app when several streams are available"
        );
        let target = devices.pop().unwrap().target;
        let slot = Arc::new(Mutex::new(Latest::default()));
        let weak = Arc::downgrade(&slot);
        let start = Instant::now();
        let thread = std::thread::spawn(move || super::super::capture(&target, &weak));
        let mut stamps = Vec::new();
        let mut dimensions = None;
        while start.elapsed() < Duration::from_millis(3850) && !thread.is_finished() {
            {
                let s = slot.lock().unwrap();
                if let (Some(img), Some(stamp)) = (&s.frame, s.heartbeat)
                    && Some(&stamp) != stamps.last()
                {
                    dimensions = Some(img.dimensions());
                    stamps.push(stamp);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(slot);
        while !thread.is_finished() && start.elapsed() < Duration::from_millis(4600) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(thread.is_finished(), "camera did not stop in time");
        thread.join().unwrap().unwrap();
        assert!(stamps.windows(2).all(|w| w[0] < w[1]));
        eprintln!(
            "camera frames={} dimensions={dimensions:?} elapsed_ms={}",
            stamps.len(),
            start.elapsed().as_millis()
        );
        assert!(stamps.len() >= 2);
    }
    #[test]
    #[ignore = "enumerate the local WinRT video sources without activating any camera"]
    fn enumerate_video_sources_without_opening() {
        let items = choices().unwrap();
        for choice in &items {
            assert!(
                matches!(&choice.target, Target::Camera{group,stream,..} if !group.is_empty()&&!stream.is_empty())
            );
        }
        eprintln!("{} colour streams available, no camera opened", items.len());
    }
    #[test]
    fn shared_reader_caps_width_without_upscaling_or_distortion() {
        let hd = output_size(3840, 2160, 1280).unwrap();
        assert_eq!((hd.Width, hd.Height), (1280, 720));
        let small = output_size(640, 480, 1920).unwrap();
        assert_eq!((small.Width, small.Height), (640, 480));
        assert!(output_size(0, 0, 640).is_err());
    }
    #[test]
    fn real_winrt_bitmap_preserves_bgra_colours_and_row_offsets() {
        let _apt = enter().unwrap();
        let bmp = SoftwareBitmap::Create(BitmapPixelFormat::Bgra8, 9, 4).unwrap();
        {
            let lock = bmp.LockBuffer(BitmapBufferAccessMode::Write).unwrap();
            let plane = lock.GetPlaneDescription(0).unwrap();
            let reference = lock.CreateReference().unwrap();
            let buffer: IMemoryBufferByteAccess = reference.cast().unwrap();
            let (mut ptr, mut len) = (std::ptr::null_mut(), 0);
            unsafe {
                buffer.GetBuffer(&mut ptr, &mut len).unwrap();
            }
            assert!(!ptr.is_null());
            for y in 0..4 {
                let idx = plane.StartIndex + plane.Stride * y;
                assert!(idx >= 0 && idx + 36 <= len as i32);
                for x in 0..9 {
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            [x, 100, y as u8, 0].as_ptr(),
                            ptr.add(idx as usize + x as usize * 4),
                            4,
                        );
                    }
                }
            }
            reference.Close().unwrap();
            lock.Close().unwrap();
        }
        let image = copy_bitmap(&bmp).unwrap();
        assert_eq!(image.get_pixel(8, 3).0, [3, 100, 8, 255]);
        assert_eq!(image.get_pixel(0, 0).0, [0, 100, 0, 255]);
        bmp.Close().unwrap();
    }
}

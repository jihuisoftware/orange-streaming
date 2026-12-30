//! Short, read-only inspection of a finished recording. Unlike the 40 ms
//! preview stream, this path preserves each decoded video presentation time.
use super::{AUDIO, Audio, Path, Reader, Result, SAMPLES, Video};
use image::RgbaImage;
use std::{sync::Arc, time::SystemTime};

const SECOND: u64 = 48_000;
const EDGE: u32 = 384;
const MAX_FRAMES: usize = 128;

pub struct SyncWindow {
    pub start: u64,
    pub end: u64,
    pub duration: u64,
    pub frames: Vec<(u64, Arc<RgbaImage>)>,
    /// Peak absolute PCM magnitude for each millisecond. The final bin may be short.
    pub peaks: Vec<u16>,
    // For invalidating the editor's local marks. Never exported.
    pub revision: (u64, SystemTime),
}

impl SyncWindow {
    /// Reopen the same seek window for a single picture at its native display
    /// size. A nearby keyframe or a different picture at the same time is not
    /// a substitute for the thumbnail the operator actually reviewed.
    pub fn native_still(
        &self,
        path: &Path,
        index: usize,
        studio_color: bool,
        current: impl Fn() -> bool,
    ) -> Result<Arc<RgbaImage>> {
        let (at, thumbnail) = self.frames.get(index).ok_or("请选择要保存的画面")?;
        if !(self.start..self.end).contains(at) || !current() {
            return Err("所选画面已失效");
        }
        let pin = orange_program::recording::recovery::open_review(path)
            .map_err(|_| "无法重新打开已完成的录像")?;
        let unchanged = || {
            pin.metadata().is_ok_and(|m| {
                m.len() == self.revision.0 && m.modified().ok() == Some(self.revision.1)
            })
        };
        if !unchanged() {
            return Err("录像已变化，请重新选择画面");
        }
        #[cfg(windows)]
        let _runtime = super::native::Runtime::start()?;
        let mut video = Video::open(path, self.start.saturating_sub(SECOND / 5), EDGE)?;
        let mut last = None;
        for _ in 0..512 + MAX_FRAMES {
            if !current() {
                return Err("已取消读取原帧");
            }
            let next = match video.next.take() {
                Some(first) => Some(first),
                None => video.reader.next()?,
            };
            let Some((pts, sample)) = next else { break };
            if last.is_some_and(|p| p >= pts) || pts > *at as i64 {
                break;
            }
            last = Some(pts);
            if pts == *at as i64 {
                if video.reader.rgba(&sample, EDGE)? != *thumbnail {
                    return Err("画面与预览不一致，请重新打开录像");
                }
                // Both native readers validate their display bounds before
                // conversion, including orientation and the visible aperture.
                let pixels = video.reader.rgba(&sample, 4096)?;
                let pixels = if studio_color {
                    #[cfg(windows)]
                    {
                        Reader::studio_still(
                            path,
                            self.start.saturating_sub(SECOND / 5),
                            pts,
                            pixels.dimensions(),
                            &current,
                        )?
                    }
                    #[cfg(not(windows))]
                    {
                        return Err("此系统使用默认色彩");
                    }
                } else {
                    pixels
                };
                if !unchanged() || !current() {
                    return Err("所选画面已失效");
                }
                return Ok(pixels);
            }
        }
        Err("无法精确定位所选画面，请重新选择")
    }

    /// Times are in 48 kHz samples, independently of the video frame rate.
    pub fn open(path: &Path, center: u64, current: impl Fn() -> bool) -> Result<Self> {
        let pin = orange_program::recording::recovery::open_review(path)
            .map_err(|_| "请先选择已完成的本机 MP4 录像或另存恢复副本")?;
        let stamp = || {
            let meta = pin.metadata()?;
            Ok::<_, std::io::Error>((meta.len(), meta.modified()?))
        };
        let revision = stamp().map_err(|_| "无法确认录像版本")?;
        #[cfg(windows)]
        let _runtime = super::native::Runtime::start()?;
        let start = center.saturating_sub(SECOND) / 48 * 48;
        let seek = start.saturating_sub(SECOND / 5);
        let mut video = Video::open(path, seek, EDGE)?;
        let duration = video.reader.duration()?;
        if center >= duration || duration > i64::MAX as u64 - SECOND {
            return Err("定位超出录像时长");
        }
        let end = (center + SECOND).min(duration);
        let mut frames = Vec::new();
        let mut last = None;
        let mut skipped = 0;
        loop {
            if !current() {
                return Err("已取消音画对齐");
            }
            let (pts, sample) = match video.next.take() {
                Some(first) => first,
                None => match video.reader.next()? {
                    Some(frame) => frame,
                    None => break,
                },
            };
            if pts >= end as i64 {
                break;
            }
            if last.is_some_and(|p| p >= pts) {
                return Err("录像的画面时间戳重复或倒退");
            }
            last = Some(pts);
            if pts < start as i64 {
                skipped += 1;
                if skipped > 512 {
                    return Err("录像定位距离关键帧过远");
                }
                continue;
            }
            if frames.len() >= MAX_FRAMES {
                return Err("两秒内超过 128 帧，无法逐帧对齐");
            }
            frames.push((pts as u64, video.reader.rgba(&sample, EDGE)?));
        }
        if frames.is_empty() {
            return Err("此处没有可用画面，请换一个时间点");
        }
        drop(video);
        let mut audio = Audio {
            reader: Reader::open_at(path, AUDIO, seek)?.ok_or("录像没有可读的音轨")?,
            packet: Vec::new(),
            pts: 0,
        };
        let mut peaks = Vec::new();
        for at in (start..end).step_by(SAMPLES) {
            if !current() {
                return Err("已取消音画对齐");
            }
            let n = SAMPLES.min((end - at) as usize);
            let mut samples = [0i16; SAMPLES];
            audio.read(at as i64, &mut samples[..n])?;
            peaks.extend(
                samples[..n]
                    .chunks(48)
                    .map(|chunk| chunk.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0)),
            );
        }
        if stamp().ok() != Some(revision) {
            return Err("录像已变化，请重新打开");
        }
        Ok(Self {
            start,
            end,
            duration,
            frames,
            peaks,
            revision,
        })
    }
}

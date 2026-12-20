//! Native readers supply presentation timestamps and raw samples. Both platforms
//! use the same packet slicing, scene clock, loop seams and calibration detector.
#[cfg(target_os = "macos")]
use super::macos as native;
#[cfg(windows)]
use super::windows as native;
use super::{Block, Result, SAMPLES};
use image::RgbaImage;
use native::{AUDIO, Reader, Sample, VIDEO};
use std::{path::Path, sync::Arc};
pub(super) fn mono(src: &[u8], rate: usize, channels: usize) -> Result<Vec<i16>> {
    if !(8000..=192000).contains(&rate) || !(1..=16).contains(&channels) {
        return Err("不支持此媒体音轨格式");
    }
    const RATE: usize = 48000;
    let n = src.len() / (channels * 2);
    if n == 0 || n > rate * 4 || !src.len().is_multiple_of(channels * 2) {
        return Err("音频块长度无效");
    }
    let input: Vec<f32> = src
        .chunks_exact(channels * 2)
        .map(|f| {
            f.as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b) as f32)
                .sum::<f32>()
                / channels as f32
        })
        .collect();
    let count = (n * RATE + rate / 2) / rate;
    Ok((0..count)
        .map(|i| {
            let pos = i * rate;
            let j = pos / RATE;
            let frac = (pos % RATE) as f32 / RATE as f32;
            (input[j] + (input[(j + 1).min(n - 1)] - input[j]) * frac).round() as i16
        })
        .collect())
}

struct Video {
    origin: i64,
    max_edge: u32,
    reader: Reader,
    next: Option<(i64, Sample)>,
    current: Option<Arc<RgbaImage>>,
}
impl Video {
    fn at(&mut self, start: i64) -> Result<Option<Arc<RgbaImage>>> {
        let start = start.saturating_add(self.origin);
        for _ in 0..128 {
            if self.next.is_none() {
                self.next = self.reader.next()?;
            }
            if self.next.as_ref().is_none_or(|(pts, _)| *pts > start) {
                return Ok(self.current.clone());
            }
            let (_, sample) = self.next.take().unwrap();
            self.current = Some(self.reader.rgba(&sample, self.max_edge)?);
        }
        Err("视频时间戳异常")
    }
}

struct Audio {
    reader: Reader,
    packet: Vec<i16>,
    pts: i64,
}
impl Audio {
    fn refill(&mut self) -> Result<bool> {
        let Some((pts, sample)) = self.reader.next()? else {
            return Ok(false);
        };
        self.pts = pts;
        self.packet = self.reader.pcm(&sample)?;
        Ok(true)
    }
    fn read(&mut self, start: i64, out: &mut [i16]) -> Result<()> {
        let end = start + out.len() as i64;
        for _ in 0..256 {
            if self.packet.is_empty() && !self.refill()? {
                return Ok(());
            }
            let tail = self
                .pts
                .checked_add(self.packet.len() as i64)
                .ok_or("音频时间戳异常")?;
            if self.pts >= end {
                return Ok(());
            }
            let from = start.max(self.pts);
            let until = end.min(tail);
            if until > from {
                out[(from - start) as usize..(until - start) as usize].copy_from_slice(
                    &self.packet[(from - self.pts) as usize..(until - self.pts) as usize],
                );
            }
            if tail > end {
                return Ok(());
            }
            self.packet.clear();
        }
        Err("音频时间戳异常")
    }
}

pub struct Decoder {
    video: Option<Video>,
    audio: Option<Audio>,
    duration: u64,
}
impl Decoder {
    pub fn open(path: &Path, video: bool, max_edge: u32, samples: usize) -> Result<Self> {
        let mut video = if video {
            let mut reader = Reader::open(path, VIDEO)?.ok_or("MP4 中没有可用视频轨道")?;
            let next = reader.next()?.ok_or("没有可解码的视频帧")?;
            Some(Video {
                origin: 0,
                max_edge,
                reader,
                current: None,
                next: Some(next),
            })
        } else {
            None
        };
        let audio = Reader::open(path, AUDIO)?.map(|reader| Audio {
            reader,
            packet: vec![],
            pts: 0,
        });
        // Media Foundation may include decoder reordering latency in the
        // first video PTS even for an MP4 whose presentation starts at zero.
        // Anchor a video-only clip at its first frame on every loop. With
        // audio we must preserve the container's audio/video offsets.
        if audio.is_none()
            && let Some(v) = &mut video
            && let Some((pts, _)) = &v.next
        {
            v.origin = (*pts).max(0);
        }
        let duration = video
            .as_ref()
            .map(|v| &v.reader)
            .or_else(|| audio.as_ref().map(|a| &a.reader))
            .ok_or("没有可用音轨")?
            .duration()?;
        Ok(Self {
            video,
            audio,
            duration: duration.max(samples as u64),
        })
    }
    pub fn head(&mut self, output: &mut [i16]) -> Result<()> {
        if let Some(a) = &mut self.audio {
            a.read(0, output)?;
        }
        Ok(())
    }
    pub fn block(&mut self, start: u64, run: u64, samples: usize) -> Result<Block> {
        let mut pcm = [0; SAMPLES];
        if let Some(a) = &mut self.audio {
            a.read(
                start as i64,
                &mut pcm[..(self.duration - start).min(samples as u64) as usize],
            )?;
        }
        let frame = if let Some(v) = &mut self.video {
            v.at(start as i64)?
        } else {
            None
        };
        Ok(Block {
            frame,
            pcm,
            start,
            duration: self.duration,
            run,
        })
    }
}

/// Inspect presentation times directly. No re-encoding, microphone or audio
/// playback, and no resampling of flash edges to the desktop preview cadence.
pub fn measure_sync(
    path: &Path,
    progress: impl FnMut(u8) -> bool,
) -> Result<orange_program::calibration::Report> {
    measure_sync_span(path, orange_program::calibration::Span::Quick, progress)
}
pub fn measure_sync_span(
    path: &Path,
    span: orange_program::calibration::Span,
    mut progress: impl FnMut(u8) -> bool,
) -> Result<orange_program::calibration::Report> {
    use orange_program::calibration::Detector;
    if !path.is_file()
        || !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("mp4"))
    {
        return Err("请选择本地 MP4 文件");
    }
    #[cfg(windows)]
    let _runtime = native::Runtime::start()?;
    let mut video = Reader::open(path, VIDEO)?.ok_or("没有可用视频轨道")?;
    let mut audio = Audio {
        reader: Reader::open(path, AUDIO)?.ok_or("没有可用音频轨道")?,
        packet: vec![],
        pts: 0,
    };
    let duration = video.duration()? as i64;
    let end = duration.min(span.limit());
    let frame_cap = 120 * ((end + 47999) / 48000);
    let mut detector = Detector::new(span);
    let mut previous: Option<i64> = None;
    for i in 0..=frame_cap {
        if !progress((previous.unwrap_or_default().clamp(0, end) * 75 / end) as u8) {
            return Err("检测已取消");
        }
        let Some((pts, frame)) = video.next()? else {
            break;
        };
        if pts >= end {
            break;
        }
        if i == frame_cap || previous.is_some_and(|p| pts < p) {
            return Err("录像帧率或显示时间戳异常");
        }
        previous = Some(pts);
        detector.video(pts, video.rgba(&frame, 160)?.as_ref());
    }
    for start in (0..end).step_by(SAMPLES) {
        if !progress((75 + start * 25 / end) as u8) {
            return Err("检测已取消");
        }
        let mut pcm = [0; SAMPLES];
        audio.read(start, &mut pcm[..SAMPLES.min((end - start) as usize)])?;
        detector.audio(start, &pcm);
    }
    detector.finish(duration)
}

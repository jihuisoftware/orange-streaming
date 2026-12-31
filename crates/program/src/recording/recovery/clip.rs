//! Non-destructive excerpts of completed Orange fragmented MP4 recordings.
//! Pin the inspected file until confirmation. Keep only offsets and timing
//! in memory, and never copy packets outside the confirmed video interval.
use super::*;
use crate::recording::avc::{Format, Picture};
use std::{ops::Range, time::SystemTime};

#[cfg(test)]
mod tests;

const VIDEO: u64 = 90_000;
// Keep long programme scans bounded independently of input file size.
const MAX_PACKETS: usize = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Revision {
    bytes: u64,
    modified: SystemTime,
    #[cfg(unix)]
    node: (u64, u64),
}
impl Revision {
    fn from_metadata(m: std::fs::Metadata) -> io::Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            bytes: m.len(),
            modified: m.modified()?,
            #[cfg(unix)]
            node: (m.dev(), m.ino()),
        })
    }
    pub fn read(path: &Path) -> io::Result<Self> {
        Self::from_metadata(std::fs::metadata(path)?)
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Packet {
    pub video: bool,
    pub dts: u64,
    pub duration: u32,
    pub cts: i32,
    pub flags: u32,
    pub size: u32,
    pub offset: u64,
}
impl Packet {
    fn sync(&self) -> bool {
        self.flags == 0x0200_0000
    }
    fn end(&self) -> u64 {
        self.dts + u64::from(self.duration)
    }
}

#[derive(Default)]
pub(super) struct Selection {
    requested: Range<u64>,
    rate: u32,
    avc: Vec<u8>,
    aac: Vec<u8>,
    video: Vec<Packet>,
    audio: Vec<Packet>,
    previous_key: Option<u64>,
    video_closed: bool,
    first_pts: u64,
    end_pts: u64,
    error: Option<&'static str>,
}
impl Selection {
    pub(super) fn configure(&mut self, header: &[u8], rate: u32) -> io::Result<()> {
        let (avcc, asc) = descriptions(header).ok_or_else(invalid)?;
        self.avc = vec![0x17, 0, 0, 0, 0];
        self.avc.extend_from_slice(avcc);
        self.aac = vec![0xaf, 0];
        self.aac.extend_from_slice(asc);
        self.rate = rate;
        Ok(())
    }
    pub(super) fn include(&mut self, p: Packet) {
        if self.error.is_some() {
            return;
        }
        if p.video {
            if self.video_closed {
                return;
            }
            let Some(pts) = p.dts.checked_add_signed(i64::from(p.cts)) else {
                self.error = Some("录像包含负画面时间，无法安全截取");
                return;
            };
            if self.video.is_empty() {
                if !p.sync() {
                    return;
                }
                if pts < self.requested.start * 90 {
                    self.previous_key = Some(pts);
                    return;
                }
                self.first_pts = pts;
            }
            if pts < self.first_pts || (self.video.is_empty() && pts < p.dts) {
                self.error = Some("画面显示顺序跨过关键帧，无法安全截取");
                return;
            }
            // A later B picture can depend on an earlier decoded P picture.
            // Stop at the first out-of-range reference rather than resuming
            // with dependents whose display timestamps happen to fit.
            let end = pts + u64::from(p.duration);
            if end > self.requested.end * 90 {
                self.video_closed = true;
                return;
            }
            self.end_pts = self.end_pts.max(end);
        } else {
            let rate = u64::from(self.rate);
            if p.dts * 1000 < self.requested.start * rate
                || p.dts * 1000 >= self.requested.end * rate
            {
                return;
            }
        }
        if self.video.len() + self.audio.len() >= MAX_PACKETS {
            self.error = Some("所选片段过长，请缩短后分次导出");
            return;
        }
        if p.video {
            self.video.push(p);
        } else {
            self.audio.push(p);
        }
    }
    fn finish(&mut self, file: &mut File) -> io::Result<Summary> {
        if let Some(error) = self.error {
            return Err(io::Error::other(error));
        }
        let Some(first) = self.video.first() else {
            let msg = match self.previous_key {
                Some(t) => format!(
                    "范围内没有完整关键帧，可把起点移到 {} 毫秒或更早，再检查范围",
                    t / 90
                ),
                None => "范围内没有完整关键帧，请扩大范围后重试".into(),
            };
            return Err(io::Error::other(msg));
        };
        // A seek flag alone does not prove that the first picture decodes independently.
        let (format, _) = Format::read(&self.avc).map_err(io::Error::other)?;
        let mut bytes = vec![0; first.size as usize];
        file.seek(SeekFrom::Start(first.offset))?;
        file.read_exact(&mut bytes)?;
        if format.picture(&bytes) != Ok(Picture::Idr) {
            return Err(invalid());
        }
        let start = self.first_pts;
        let end = self.end_pts;
        let last_picture = self
            .video
            .iter()
            .map(|p| p.dts.saturating_add_signed(i64::from(p.cts)))
            .max()
            .ok_or_else(invalid)?;
        let scale = u64::from(self.rate);
        let origin = (first.dts * scale).div_ceil(VIDEO);
        let audio_start = (start * scale).div_ceil(VIDEO);
        let limit = end * scale / VIDEO;
        // The actual AAC-LC payload represents 1024 samples regardless of
        // whether a damaged timestamp shortens its declared duration.
        self.audio
            .retain(|a| a.dts >= audio_start && a.end().max(a.dts + 1024) <= limit);
        let Some(audio) = self.audio.first() else {
            return Err(io::Error::other("该范围没有完整音频包，请扩大范围后重试"));
        };
        if self.audio.iter().any(|a| !a.sync())
            || self
                .video
                .iter()
                .any(|v| !matches!(v.flags, 0x0200_0000 | 0x0101_0000))
        {
            return Err(invalid());
        }
        Ok(Summary {
            from_ms: self.requested.start,
            to_ms: self.requested.end,
            decode_start_90k: first.dts,
            start_90k: start,
            end_90k: end,
            last_picture_90k: last_picture,
            previous_key_90k: self.previous_key,
            audio_rate: self.rate,
            audio_delay: audio.dts - origin,
            audio_end: self.audio.last().ok_or_else(invalid)?.end() - origin,
            frames: self.video.len() as u64,
            audio_packets: self.audio.len() as u64,
            payload_bytes: self
                .video
                .iter()
                .chain(self.audio.iter())
                .map(|p| u64::from(p.size))
                .sum(),
        })
    }
}

#[derive(Debug, Clone, Copy, serde::Serialize, PartialEq, Eq)]
pub struct Summary {
    pub from_ms: u64,
    pub to_ms: u64,
    pub decode_start_90k: u64,
    pub start_90k: u64,
    pub end_90k: u64,
    pub last_picture_90k: u64,
    pub previous_key_90k: Option<u64>,
    pub audio_rate: u32,
    pub audio_delay: u64,
    pub audio_end: u64,
    pub frames: u64,
    pub audio_packets: u64,
    pub payload_bytes: u64,
}

pub struct Prepared {
    source: PathBuf,
    file: File,
    revision: Revision,
    selection: Selection,
    summary: Summary,
}

fn unchanged(path: &Path, file: &File, revision: Revision) -> io::Result<()> {
    if Revision::from_metadata(file.metadata()?)? != revision || Revision::read(path)? != revision {
        return Err(io::Error::other("原录像已变化，请重新打开回放并选取范围"));
    }
    Ok(())
}

/// The requested bounds are absolute playback milliseconds, end exclusive.
/// A pending request holds a shared read handle, never an output file.
pub fn prepare(
    path: &Path,
    range_ms: Range<u64>,
    mut cancel: impl FnMut() -> bool,
) -> io::Result<Prepared> {
    if range_ms.is_empty() || range_ms.end > u64::from(u32::MAX) {
        return Err(io::Error::other("请设置有效的片段起止时间"));
    }
    checkpoint(&mut cancel)?;
    let mut file = open_review(path)?;
    let revision = Revision::from_metadata(file.metadata()?)?;
    let mut selection = Selection {
        requested: range_ms,
        ..Default::default()
    };
    let source = select(&mut file, &mut cancel, Some(&mut selection))?.report;
    checkpoint(&mut cancel)?;
    if !source.indexed || source.discarded() != 0 {
        return Err(io::Error::other("录像结构或索引不完整，请先另存恢复副本"));
    }
    if [&source.timing.video, &source.timing.audio]
        .iter()
        .any(|t| t.reversals != 0 || t.duplicates != 0)
    {
        return Err(io::Error::other("录像时间戳重复或倒退，无法截取"));
    }
    let summary = selection.finish(&mut file)?;
    unchanged(path, &file, revision)?;
    Ok(Prepared {
        source: path.to_owned(),
        file,
        revision,
        selection,
        summary,
    })
}

impl Prepared {
    pub fn summary(&self) -> Summary {
        self.summary
    }
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// Merge the two tracks by decode time with video first on a tie. Publish
    /// only after validating the temporary file, never replacing an existing file.
    /// The callback receives copied and total payload bytes. Return true to cancel.
    pub fn save(self, path: &Path, progress: impl FnMut(u64, u64) -> bool) -> io::Result<u64> {
        self.write_clip(path, None, progress)
    }

    /// Preserve the picture and both clocks, replacing every AAC access unit
    /// with silence. Progress is measured in selected source payload bytes.
    /// Audio is never copied, even when a source packet is shorter than silence.
    pub fn save_silent(
        mut self,
        path: &Path,
        progress: impl FnMut(u64, u64) -> bool,
    ) -> io::Result<u64> {
        let (_, channels) = mp4::audio_format(&self.selection.aac).map_err(io::Error::other)?;
        // Plain AAC-LC, 1024 samples. Keep the rate index and channel layout
        // but do not carry over encoder extensions or source-specific flags.
        self.selection.aac.truncate(4);
        self.selection.aac[3] &= 0xf8;
        // Raw AAC-LC frames for a zero spectrum (single or paired channel).
        let silence: &[u8] = match channels {
            1 => &[0x01, 0x18, 0x20, 0x07],
            2 => &[0x21, 0x10, 0x04, 0x60, 0x8c, 0x1c],
            _ => return Err(invalid()),
        };
        self.write_clip(path, Some(silence), progress)
    }

    fn write_clip(
        mut self,
        path: &Path,
        silence: Option<&[u8]>,
        mut progress: impl FnMut(u64, u64) -> bool,
    ) -> io::Result<u64> {
        if !path.is_absolute()
            || !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
        {
            return Err(io::Error::other("请选择新的 MP4 文件名"));
        }
        if path.try_exists()? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let total = self.summary.payload_bytes;
        let mut done = 0;
        checkpoint(&mut || progress(done, total))?;
        unchanged(&self.source, &self.file, self.revision)?;
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(invalid)?)?;
        let mut output = vec![];
        let mut buffer = vec![];
        let s = &self.selection;
        let mut mux = mp4::Mux::open(&s.avc, &s.aac, &mut output).map_err(io::Error::other)?;
        let mut video = s.video.iter().peekable();
        let mut audio = s.audio.iter().peekable();
        let origin = self.summary.decode_start_90k;
        let rate = u64::from(s.rate);
        let audio_origin = (origin * rate).div_ceil(VIDEO);
        while video.peek().is_some() || audio.peek().is_some() {
            checkpoint(&mut || progress(done, total))?;
            let use_video = match (video.peek(), audio.peek()) {
                (Some(v), Some(a)) => (v.dts - origin) * rate <= (a.dts - audio_origin) * VIDEO,
                (v, None) => v.is_some(),
                _ => false,
            };
            let p = if use_video {
                video.next()
            } else {
                audio.next()
            }
            .ok_or_else(invalid)?;
            let data = if let Some(packet) = silence.filter(|_| !use_video) {
                packet
            } else {
                buffer.resize(p.size as usize, 0);
                self.file.seek(SeekFrom::Start(p.offset))?;
                self.file.read_exact(&mut buffer)?;
                &buffer
            };
            let time = p.dts - if use_video { origin } else { audio_origin };
            let sample = mp4::Sample {
                dts: time,
                duration: p.duration,
                size: data.len() as u32,
                sync: p.sync(),
                cts: p.cts,
            };
            mux.copy_sample(use_video, sample, data, &mut output)
                .map_err(io::Error::other)?;
            tmp.write_all(&output)?;
            output.clear();
            done += u64::from(p.size);
        }
        let patch = mux.finish(&mut output);
        tmp.write_all(&output)?;
        patch.apply(tmp.as_file_mut())?;
        let result = plan(tmp.as_file_mut(), &mut || progress(done, total))?.report;
        if !result.indexed
            || result.discarded() != 0
            || result.frames != self.summary.frames
            || result.audio_packets != self.summary.audio_packets
            || result.timing.video.first_pts_us
                != Some(((self.summary.start_90k - origin) * 1_000_000 / VIDEO) as i64)
            || result.timing.video.end_us
                != Some(((self.summary.end_90k - origin) * 1_000_000 / VIDEO) as i64)
        {
            return Err(invalid());
        }
        tmp.as_file().sync_all()?;
        unchanged(&self.source, &self.file, self.revision)?;
        checkpoint(&mut || progress(done, total))?;
        tmp.persist_noclobber(path).map_err(|e| e.error)?;
        Ok(result.file_bytes)
    }
}

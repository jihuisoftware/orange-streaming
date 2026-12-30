//! Fragmented MP4 without a second encoder. Input is the same length-prefixed
//! AVC and raw AAC data that the worker sends to RTMP. Only a bounded window
//! is retained, so an interrupted file needs no final movie-wide sample table.
pub(super) mod boxes;
mod config;
use config::Config;
pub(super) use config::audio_format;

type Result<T> = std::result::Result<T, &'static str>;
const VIDEO_SCALE: u32 = 90_000;
const MAX_FRAGMENT_BYTES: usize = 4 * 1024 * 1024;
const MAX_SAMPLES: usize = 256;
pub(super) const MAX_INDEX: usize = 86_400;
pub(super) struct Header {
    pub duration: usize,
    pub rate: u32,
    pub legacy: bool,
}
pub(super) fn header_for(avcc: &[u8], asc: &[u8], legacy: bool) -> Option<(Header, Vec<u8>)> {
    let mut video = vec![0x17, 0, 0, 0, 0];
    let mut audio = vec![0xaf, 0];
    video.extend_from_slice(avcc);
    audio.extend_from_slice(asc);
    let cfg = Config::read(&video, &audio).ok()?;
    let mut bytes = Vec::new();
    let duration = boxes::init(&cfg, &mut bytes, !legacy);
    Some((
        Header {
            duration,
            rate: cfg.rate,
            legacy,
        },
        bytes,
    ))
}

pub(super) fn matches_header(header: &[u8], avcc: &[u8], asc: &[u8]) -> Option<Header> {
    // Only the final mehd value may differ from either canonical header.
    for layout in [false, true] {
        let (format, mut expected) = header_for(avcc, asc, layout)?;
        if expected.len() != header.len() {
            continue;
        }
        let range = format.duration..format.duration + 4;
        expected[range.clone()].copy_from_slice(header.get(range)?);
        if expected == header {
            return Some(format);
        }
    }
    None
}

#[derive(Default)]
pub struct DurationPatch {
    pub(super) offset: usize,
    pub(super) millis: u64,
}
impl DurationPatch {
    pub fn apply(&self, file: &mut (impl std::io::Write + std::io::Seek)) -> std::io::Result<()> {
        let value = u32::try_from(self.millis).map_err(|_| std::io::ErrorKind::InvalidData)?;
        file.seek(std::io::SeekFrom::Start(self.offset as u64))?;
        file.write_all(&value.to_be_bytes())?;
        file.seek(std::io::SeekFrom::End(0))?;
        Ok(())
    }
}
const INTERVAL_MS: u32 = 240;
const INVALID: &str = "录像音视频包无效";

pub(super) struct Sample {
    pub(super) dts: u64,
    pub(super) duration: u32,
    pub(super) size: u32,
    pub(super) sync: bool,
    pub(super) cts: i32,
}
#[derive(Default)]
struct Track {
    samples: Vec<Sample>,
    data: Vec<u8>,
    last: Option<u64>,
    step: u32,
}
impl Track {
    fn reset_fragment(&mut self) {
        self.samples.clear();
        self.data.clear();
    }
    fn time(&mut self, raw: u64, tolerance: u64) -> Result<u64> {
        let Some(prev) = self.last else {
            return Ok(raw);
        };
        let expected = prev + u64::from(self.step);
        // Integer RTMP millisecond timestamps lose fractional audio ticks.
        // Restore the codec cadence only within that rounding uncertainty.
        let dts = if raw.abs_diff(expected) <= tolerance {
            expected
        } else {
            raw
        };
        if dts <= prev {
            return Err("录像时间戳重复或倒退，已保留此前完整片段");
        }
        let duration = u32::try_from(dts - prev).map_err(|_| INVALID)?;
        if let Some(last) = self.samples.last_mut() {
            last.duration = duration;
        }
        Ok(dts)
    }
    fn push(&mut self, dts: u64, sync: bool, cts: i32, data: &[u8]) {
        self.last = Some(dts);
        self.samples.push(Sample {
            dts,
            duration: self.step,
            size: data.len() as u32,
            sync,
            cts,
        });
        self.data.extend_from_slice(data);
    }
}

pub struct Mux {
    duration: DurationPatch,
    video: Track,
    audio: Track,
    format: super::avc::Format,
    rate: u32,
    anchor: Option<u32>,
    sequence: u32,
    position: u64,
    index: Vec<(u64, u64)>,
}
impl Mux {
    pub fn open(video: &[u8], audio: &[u8], out: &mut Vec<u8>) -> Result<Self> {
        let cfg = Config::read(video, audio)?;
        let at = out.len();
        let offset = boxes::init(&cfg, out, true);
        Ok(Self {
            duration: DurationPatch { offset, millis: 0 },
            video: Track {
                step: 3600,
                ..Default::default()
            },
            audio: Track {
                step: 1024,
                ..Default::default()
            },
            format: cfg.format,
            rate: cfg.rate,
            anchor: None,
            sequence: 0,
            position: (out.len() - at) as u64,
            index: Vec::new(),
        })
    }

    fn flush(&mut self, out: &mut Vec<u8>) {
        if self.anchor.take().is_none() {
            return;
        }
        if let Some(first) = self.video.samples.first()
            && first.sync
            && self.index.len() < MAX_INDEX
        {
            self.index.push((first.dts, self.position));
        }
        self.sequence += 1;
        for (track, scale) in [(&self.video, VIDEO_SCALE), (&self.audio, self.rate)] {
            for s in &track.samples {
                let end = (s.dts + u64::from(s.duration)).saturating_add_signed(i64::from(s.cts));
                self.duration.millis = self
                    .duration
                    .millis
                    .max((1000 * end).div_ceil(u64::from(scale)));
            }
        }
        let start = out.len();
        boxes::fragment(self.sequence, &self.video, &self.audio, out);
        self.position += (out.len() - start) as u64;
        self.video.reset_fragment();
        self.audio.reset_fragment();
    }
    /// Each non-empty append contains only complete boxes. The caller can
    /// roll a failed short write back to its previous byte position.
    pub fn packet(&mut self, kind: u8, ms: u32, payload: &[u8], out: &mut Vec<u8>) -> Result<()> {
        if payload.len() > 2 * 1024 * 1024 || payload.get(1) != Some(&1) {
            return Err(INVALID);
        }
        let (dts, key, cts, data) = match kind {
            9 if payload.len() > 5 && payload[0] & 15 == 7 => {
                let body = &payload[5..];
                let key = self.format.picture(body)? == super::avc::Picture::Idr;
                if self.video.last.is_none() && !key {
                    return Err("MP4 录像首帧缺少 IDR");
                }
                let cts = i32::from_be_bytes([payload[2], payload[3], payload[4], 0]) >> 8;
                let raw = u64::from(ms) * 90;
                if let Some(prev) = self.video.last {
                    let gap = raw.saturating_sub(prev);
                    self.video.step = match gap {
                        2911..=3089 => 3000,
                        3600 => 3600,
                        1..=90000 => gap as u32,
                        _ => self.video.step,
                    };
                }
                (self.video.time(raw, 89)?, key, cts * 90, body)
            }
            8 if payload.len() > 2 && payload[0] >> 4 == 10 => {
                let raw = (u64::from(ms) * u64::from(self.rate) + 500) / 1000;
                (
                    self.audio.time(raw, u64::from(self.rate) / 500)?,
                    true,
                    0,
                    &payload[2..],
                )
            }
            _ => return Err(INVALID),
        };
        self.boundary(ms, kind == 9 && key, data.len(), out);
        if kind == 9 {
            self.video.push(dts, key, cts, data);
        } else {
            self.audio.push(dts, key, cts, data);
        }
        Ok(())
    }
    fn boundary(&mut self, ms: u32, key: bool, bytes: usize, out: &mut Vec<u8>) {
        if self
            .anchor
            .is_some_and(|t| ms.saturating_sub(t) >= INTERVAL_MS)
            || key
            || self.video.samples.len() + self.audio.samples.len() >= MAX_SAMPLES
            || self.video.data.len() + self.audio.data.len() + bytes > MAX_FRAGMENT_BYTES
        {
            self.flush(out);
        }
        self.anchor.get_or_insert(ms);
    }

    /// Copy a verified MP4 sample with its native time base. Going through
    /// integer RTMP timestamps would change 30 fps and AAC packet boundaries.
    pub(super) fn copy_sample(
        &mut self,
        video: bool,
        sample: Sample,
        data: &[u8],
        out: &mut Vec<u8>,
    ) -> Result<()> {
        let Sample {
            dts,
            duration,
            sync,
            size,
            cts,
        } = sample;
        let (track, scale) = if video {
            (&self.video, VIDEO_SCALE)
        } else {
            (&self.audio, self.rate)
        };
        if data.is_empty()
            || data.len() > 2 * 1024 * 1024
            || size as usize != data.len()
            || duration == 0
            || track.last.is_some_and(|prev| prev >= dts)
        {
            return Err(INVALID);
        }
        if video {
            let picture = self.format.picture(data)?;
            if picture == super::avc::Picture::Supplemental
                || (picture == super::avc::Picture::Idr) != sync
                || (track.last.is_none() && !sync)
            {
                return Err(INVALID);
            }
        }
        // Separate runs when the source had an explicit timestamp gap.
        if track
            .samples
            .last()
            .is_some_and(|s| s.dts + u64::from(s.duration) != dts)
        {
            self.flush(out);
        }
        let ms = u32::try_from(dts * 1000 / u64::from(scale)).map_err(|_| INVALID)?;
        self.boundary(ms, video && sync, data.len(), out);
        let track = if video {
            &mut self.video
        } else {
            &mut self.audio
        };
        track.step = duration;
        track.push(dts, sync, cts, data);
        Ok(())
    }
    /// AAC-LC sample rate from the validated sequence header.
    pub fn audio_rate(&self) -> u32 {
        self.rate
    }

    /// Called immediately after accepting a video packet. One millisecond
    /// of upward rounding keeps a 30 fps seek on the intended picture.
    pub fn last_picture_ms(&self) -> Option<u64> {
        let sample = self.video.samples.last()?;
        Some(
            sample
                .dts
                .checked_add_signed(i64::from(sample.cts))?
                .div_ceil(90),
        )
    }
    pub fn finish(mut self, out: &mut Vec<u8>) -> DurationPatch {
        self.flush(out);
        boxes::index(&self.index, out);
        self.duration
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn broken_configuration_and_unsupported_audio_are_rejected_before_output() {
        for n in 0..255 {
            let mut bad = vec![0x17, 0, 0, 0, 0, 1, 100, 0, 40, 255, 225, 0, n];
            bad.resize(13 + n as usize, 0);
            let mut bytes = vec![];
            assert!(Mux::open(&bad, &[0xaf, 0, 0x11, 0x88], &mut bytes).is_err());
            assert!(bytes.is_empty());
        }
    }
}

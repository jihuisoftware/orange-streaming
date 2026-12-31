//! Shared stream/recording AAC routing. Platform transforms live on the
//! programme thread and emit timestamped AVC/AAC messages in the same format.
use crate::rtmp::Message;
#[cfg(any(target_os = "macos", test))]
mod priming;
mod tail;
pub(crate) use tail::RecordingTail;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{AudioEncoder, VideoEncoder, encoders};
#[cfg(target_os = "macos")]
mod apple;
#[cfg(any(target_os = "macos", test))]
mod avcc;
#[cfg(target_os = "macos")]
pub use apple::{AudioEncoder, VideoEncoder, encoders};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub const RATE: usize = orange_program::signal::SAMPLE_RATE as usize;
pub const FRAME_SAMPLES: usize = orange_program::monitor_feed::SAMPLES;

pub struct AudioPackets {
    pub stream: Vec<Message>,
    // None shares the stream packets. Some(empty) explicitly forbids sharing.
    pub recording: Option<Vec<Message>>,
}

/// One common AAC bitstream until the recording needs a different mix.
/// Video and network audio never depend on the private recording transform.
pub struct AudioOutputs<const N: usize> {
    main: AudioEncoder,
    private: Option<AudioEncoder>,
    local_only: bool,
    history: std::collections::VecDeque<[i16; N]>,
    recently_split: u8,
}
impl<const N: usize> AudioOutputs<N> {
    // Every 8 blocks at 25 fps, or 16 at 30 fps, the AAC and video
    // boundaries coincide. Keep one full cycle plus the partial one.
    const CYCLE: usize = match N {
        1920 => 8,
        1600 => 16,
        _ => panic!("unexpected audio block size"),
    };
    pub fn new(local_only: bool) -> Result<Self> {
        Ok(Self {
            main: AudioEncoder::new()?,
            private: None,
            local_only,
            history: std::collections::VecDeque::with_capacity(Self::CYCLE * 2),
            recently_split: 0,
        })
    }
    pub fn count(&self) -> usize {
        1 + usize::from(self.private.is_some())
    }
    pub fn header(&self) -> Result<Message> {
        self.main.header()
    }
    pub fn silence_pending(&mut self) {
        self.main.pcm.fill(0);
        if let Some(branch) = &mut self.private {
            branch.pcm.fill(0);
        }
        for chunk in &mut self.history {
            chunk.fill(0);
        }
    }
    fn split(&self, sample: u64) -> Result<AudioEncoder> {
        let mut branch = AudioEncoder::new()?;
        if !matches!((self.header()?,branch.header()?),(Message::Audio(_,a),Message::Audio(_,b)) if a==b)
        {
            return Err("recording AAC configuration mismatch".into());
        }
        // Replay recent recording blocks from a shared boundary to prime the
        // filter bank and align the partial AAC block. Discard warm-up packets.
        let start = sample - self.history.len() as u64 * N as u64;
        debug_assert!(start.is_multiple_of(1024));
        branch.audio_sample = start;
        for pcm in &self.history {
            branch.frame(pcm)?;
        }
        Ok(branch)
    }
    // A finite programme may end in the middle of an AAC access unit.
    // Supply silence to release delayed real samples, but publish only the
    // units that start before the first excluded programme sample.
    fn complete_branch(encoder: &mut AudioEncoder, end: u64) -> Result<Vec<Message>> {
        let mut result = Vec::new();
        for _ in 0..8 {
            for packet in encoder.frame(&[0; N])? {
                let Message::Audio(ms, _) = &packet else {
                    return Err("invalid AAC tail".into());
                };
                // Packet timestamps wrap in long RTMP sessions. Allow for
                // rounding a native sample time to whole milliseconds.
                if tail::after_end(*ms, end) {
                    return Ok(result);
                }
                result.push(packet);
            }
        }
        Err("AAC encoder did not reach programme end".into())
    }
    pub fn finish(
        &mut self,
        end: u64,
        recorder: &crate::recording::Recorder,
    ) -> Result<AudioPackets> {
        let stream = Self::complete_branch(&mut self.main, end)?;
        let recording = match (recorder.armed_run(), self.private.as_mut()) {
            (None, _) => Some(Vec::new()),
            (Some(run), Some(branch)) => {
                Some(Self::complete_branch(branch, end).unwrap_or_else(|_| {
                    recorder.audio_failed(run);
                    Vec::new()
                }))
            }
            (Some(_), None) if self.local_only || self.recently_split == 0 => None,
            // Never substitute public audio for a missing recording mix.
            _ => Some(Vec::new()),
        };
        Ok(AudioPackets { stream, recording })
    }
    pub fn frame(
        &mut self,
        sample: u64,
        mixed: &orange_program::mix::Outputs<N>,
        recorder: &crate::recording::Recorder,
    ) -> Result<AudioPackets> {
        if self.local_only {
            return Ok(AudioPackets {
                stream: self.main.frame(&mixed.recording.pcm)?,
                recording: None,
            });
        }
        let stream = self.main.frame(&mixed.stream.pcm)?;
        if self.history.len() == Self::CYCLE * 2 {
            self.history.drain(..Self::CYCLE);
        }
        if mixed.stream.pcm != mixed.recording.pcm {
            self.recently_split = (Self::CYCLE * 2) as u8;
        } else {
            self.recently_split = self.recently_split.saturating_sub(1);
        }
        let recording = match recorder.armed_run() {
            None => {
                self.private = None;
                Some(Vec::new())
            }
            Some(_) if self.private.is_none() && self.recently_split == 0 => None,
            Some(run) => {
                let encoded = (|| -> Result<Vec<Message>> {
                    if self.private.is_none() {
                        self.private = Some(self.split(sample)?);
                    }
                    self.private.as_mut().unwrap().frame(&mixed.recording.pcm)
                })();
                Some(match encoded {
                    Ok(packets) => packets,
                    Err(_) => {
                        self.private = None;
                        recorder.audio_failed(run);
                        Vec::new()
                    }
                })
            }
        };
        self.history.push_back(mixed.recording.pcm);
        Ok(AudioPackets { stream, recording })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::video::Profile;
    #[test]
    #[ignore = "requires native H.264 and AAC encoders"]
    fn produces_avc_aac_headers_and_periodic_keyframes() {
        let mut enc = VideoEncoder::new(320, 180, &Profile::default()).unwrap();
        #[cfg(target_os = "macos")]
        assert!(
            enc.has_source_pool(),
            "VideoToolbox source pool unavailable"
        );
        let mut sound = AudioEncoder::new().unwrap();
        let headers = [enc.header().unwrap(), sound.header().unwrap()];
        assert!(matches!(&headers[0],Message::Video(0,v) if v.starts_with(&[0x17,0,0,0,0,1])));
        assert!(matches!(&headers[1],Message::Audio(0,v) if v.starts_with(&[0xaf,0,0x11,0x88])));
        let mut keyframes = 0;
        let mut audio = 0;
        for i in 0..65 {
            let frame = vec![i; 320 * 180 * 4];
            for packet in enc
                .frame(&frame)
                .unwrap()
                .into_iter()
                .chain(sound.frame(&[0; FRAME_SAMPLES]).unwrap())
            {
                match packet {
                    Message::Video(_, d) if d[0] == 0x17 => keyframes += 1,
                    Message::Audio(_, _) => audio += 1,
                    _ => (),
                }
            }
        }
        assert!(
            keyframes >= 2 && audio > 60,
            "keys={keyframes} audio={audio}"
        );
    }
}

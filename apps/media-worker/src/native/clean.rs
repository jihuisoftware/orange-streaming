//! A local-only video branch used when the same canvas also has a network
//! destination. Its feed has no publishing subscribers. Every sample still
//! runs through the existing recording, segment, replay and audio-tail path.
use super::{AudioPackets, Canvas, Feed, Message, Result, VideoEncoder};
use crate::recording::Recorder;
use orange_program::video::Profile;
use std::sync::Arc;

pub(super) struct Lane {
    encoder: VideoEncoder,
    feed: Feed,
    pub(super) pixels: Vec<u8>,
}
impl Lane {
    pub(super) fn new(
        profile: &Profile,
        canvas: Canvas,
        recorder: Arc<Recorder>,
        audio: Message,
    ) -> Result<Box<Self>> {
        let (width, height) = profile.resolution.size(canvas);
        let encoder = VideoEncoder::new(width, height, profile)?;
        let feed = Feed::new(recorder, Some(canvas));
        feed.send(encoder.header()?)?;
        feed.send(audio)?;
        Ok(Box::new(Self {
            encoder,
            feed,
            pixels: vec![0; (width * height * 4) as usize],
        }))
    }
    pub(super) fn publish(
        &mut self,
        sound: &AudioPackets,
        at: u64,
        recording: &[i16],
    ) -> Result<()> {
        for packet in self.encoder.frame(&self.pixels)? {
            self.feed.native_picture(packet, at, recording)?;
        }
        self.audio(sound)
    }
    pub(super) fn audio(&self, sound: &AudioPackets) -> Result<()> {
        self.feed.audio(&sound.stream, sound.recording.as_deref())?;
        Ok(())
    }
}

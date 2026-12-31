//! A local-only video branch used when the same canvas also has a network
//! destination. Its feed has no publishing subscribers. Every sample still
//! runs through the existing recording, segment, replay and audio-tail path.
use super::{AudioPackets, Canvas, Feed, Message, Result, isolated};
use crate::recording::Recorder;
use orange_program::video::Profile;
use std::sync::Arc;

pub(super) struct Lane {
    pub(super) encoder: isolated::Lane,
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
        let (encoder, header) = isolated::Lane::open(profile, canvas, isolated::Role::Clean)?;
        let feed = Feed::new(recorder, Some(canvas));
        feed.send(header)?;
        feed.send(audio)?;
        Ok(Box::new(Self {
            encoder,
            feed,
            pixels: vec![0; (width * height * 4) as usize],
        }))
    }
    pub(super) fn status(&self) -> serde_json::Value {
        self.encoder.status()
    }
    pub(super) fn flush_file(&mut self, until: std::time::Instant, end: u64) {
        self.encoder.flush_file(until, &self.feed, end);
    }
    pub(super) fn begin(&mut self, at: u64, cover_changed: bool) {
        if self.feed.take_backup_keyframe() {
            self.encoder.request_keyframe();
        }
        self.encoder
            .begin(at, &mut self.pixels, &self.feed, cover_changed)
    }
    pub(super) fn publish(
        &mut self,
        sound: &AudioPackets,
        at: u64,
        recording: &[i16],
        until: std::time::Instant,
    ) -> Result<()> {
        if self
            .encoder
            .finish(until, &self.feed, at, &mut self.pixels, recording, sound)?
        {
            self.audio(sound)?;
        }
        Ok(())
    }
    pub(super) fn audio(&self, sound: &AudioPackets) -> Result<()> {
        if !self.encoder.recovering() {
            self.feed.audio(&sound.stream, sound.recording.as_deref())?;
        }
        Ok(())
    }
}

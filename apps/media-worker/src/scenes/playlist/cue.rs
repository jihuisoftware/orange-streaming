//! A card cue belongs to one successfully published visit. It is not
//! an independent deck. Only prepared pixels and PCM reach the frame loop.
use super::{Playlist, Run, Switcher, Value, json};
use crate::cards::{Frame, Images};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cue {
    /// One-based index into the compact collection sent at confirmation.
    pub card: u8,
    pub delay_seconds: u16,
}

impl super::Request {
    pub(super) fn validate_cues(&self) -> Result<(), &'static str> {
        let invalid = "invalid playlist card";
        if self.cards.len() > orange_program::scene::card::deck::MAX_CARDS
            || self.cards.is_empty() != self.card_epoch.is_none()
        {
            return Err(invalid);
        }
        let mut used = vec![false; self.cards.len()];
        for (i, item) in self.items.iter().enumerate() {
            if let Some(cue) = item.cue {
                let Some(slot) = cue
                    .card
                    .checked_sub(1)
                    .and_then(|n| used.get_mut(n as usize))
                else {
                    return Err(invalid);
                };
                *slot = true;
                let final_visit =
                    self.finish_after.is_none() && self.rounds == 1 && i + 1 == self.items.len();
                if !orange_program::scene::playlist::delay_fits(
                    cue.delay_seconds,
                    item.hold,
                    item.transition,
                    final_visit,
                ) {
                    return Err(invalid);
                }
            }
        }
        if used.contains(&false)
            || self
                .cards
                .iter()
                .any(|c| c.seconds == 0 || c.validate(None).is_err())
        {
            return Err(invalid);
        }
        Ok(())
    }
    pub(crate) async fn rasterize(&mut self, room: &crate::Room) -> Result<(), &'static str> {
        if self.cards.is_empty() {
            return Ok(());
        }
        self.stage_narration(room)?;
        let controller = room.cards.as_ref().ok_or("card unavailable")?;
        self.prepared = controller
            .playlist_images(
                std::mem::take(&mut self.cards),
                room.config.video.resolution,
            )
            .await?;
        Ok(())
    }
}

pub(super) struct Live {
    run: u64,
    round: u64,
    index: u32,
    version: u64,
    gate: u64,
    pub(super) due: u64,
    images: Arc<Images>,
    duration: u64,
    reading: Option<super::speech::Reading>,
    visible: bool,
}
impl Live {
    pub(super) fn speaking(&self) -> bool {
        self.reading.as_ref().is_some_and(|r| r.started())
    }
    fn new(run: &Run, sample: u64, version: u64) -> Option<Self> {
        let cue = run.item().cue?;
        let images = run
            .images
            .get(usize::from(cue.card.checked_sub(1)?))?
            .clone();
        Some(Self {
            run: run.event.run,
            round: run.event.round,
            index: run.event.index,
            version,
            gate: run.gate,
            due: sample + u64::from(cue.delay_seconds) * 48000,
            duration: images.duration?,
            reading: run.book.get(run.event.index),
            images,
            visible: false,
        })
    }
    fn status(&self, sample: u64) -> Value {
        let elapsed = sample.saturating_sub(self.due);
        json!({"run":self.run,"round":self.round,"index":self.index,"version":self.version,
        "ticker":self.images.ticker_direction(),"visible":self.visible,"due_sample_48k":self.due,
        "reading":self.reading.as_ref().map(|r|json!({"started":r.started(),"remaining_ms":r.remaining().div_ceil(48)})),
        "remaining_ms":if sample<self.due{(self.due-sample).div_ceil(48)}else{
            self.duration.saturating_sub(elapsed).div_ceil(48)
        }})
    }
}
impl Playlist {
    fn note(&mut self, action: &str, sample: u64, reporter: Option<&orange_sessions::Reporter>) {
        self.cue_revision += 1;
        if let (Some(c), Some(writer)) = (&self.cue, reporter) {
            writer.observe(
                &json!({"scene_card_event":{"run":c.run,"round":c.round,"index":c.index,
                "ticker":c.images.ticker_direction(),"version":c.version,"action":action,"sample_48k":sample}}),
            );
        }
    }
    pub(super) fn stop_reading(
        &mut self,
        reason: &str,
        sample: u64,
        reporter: Option<&orange_sessions::Reporter>,
    ) {
        if let Some(cue) = &mut self.cue
            && cue.reading.take().is_some()
        {
            if reason != "narration_finished" {
                // A cancelled line no longer needs to extend the graphic.
                cue.duration = cue.images.duration.unwrap_or(cue.duration);
            }
            self.note(reason, sample, reporter);
        }
    }

    pub(in crate::scenes) fn clear_cue(
        &mut self,
        reason: &str,
        sample: u64,
        reporter: Option<&orange_sessions::Reporter>,
    ) {
        if self.cue.is_some() {
            self.stop_reading("narration_stopped", sample, reporter);
            self.note(reason, sample, reporter);
            self.cue = None;
        }
    }
    pub(super) fn applied(
        &mut self,
        sample: u64,
        version: u64,
        reporter: Option<&orange_sessions::Reporter>,
    ) {
        self.cue = self
            .active
            .as_ref()
            .and_then(|run| Live::new(run, sample, version));
        if self.cue.is_some() {
            self.note("armed", sample, reporter);
        }
    }
    pub(in crate::scenes) fn sync_status(&self) -> Value {
        json!({"version":1,"epoch":self.card_epoch,"revision":self.cue_revision})
    }
    pub(super) fn describe_cue(&self, view: &mut Value, sample: u64) {
        if let Some(cue) = &self.cue {
            let clock = self
                .active
                .as_ref()
                .filter(|r| r.event.run == cue.run)
                .and_then(|r| r.paused)
                .unwrap_or(sample);
            view["card"] = cue.status(clock);
        }
    }
}

impl Switcher {
    pub fn dismiss_card(&self, run: u64, version: u64) -> Result<(), &'static str> {
        let mut s = self.state.lock().unwrap();
        let sample = s.automation.clock;
        if !s
            .playlist
            .cue
            .as_ref()
            .is_some_and(|c| c.run == run && c.version == version)
        {
            return Err("playlist card changed");
        }
        s.playlist
            .clear_cue("hidden", sample, self.reporter.as_ref());
        Ok(())
    }

    /// The approved scenes continue in the background, but all cards
    /// for this run are disarmed, including a pending or preloaded visit.
    pub fn detach_cards(&self) {
        let mut s = self.state.lock().unwrap();
        let sample = s.automation.clock;
        s.playlist.card_epoch += 1;
        s.playlist
            .clear_cue("detached", sample, self.reporter.as_ref());
        if let Some(active) = &mut s.playlist.active {
            active.images.clear();
            active.book = Default::default();
        }
    }

    #[cfg(test)]
    pub fn card_frame(&self, sample: u64, gate: Option<u64>, occupied: bool) -> Option<Frame> {
        self.linked_frame::<1920>(sample, gate, occupied, None, 0)
            .map(|v| v.0)
    }
    /// Resolve picture and sound together. A busy presenter suppresses the
    /// rest of this line, without hiding the card or delaying the next take.
    pub fn linked_frame<const N: usize>(
        &self,
        sample: u64,
        gate: Option<u64>,
        occupied: bool,
        pcm: Option<&mut [i16; N]>,
        delay_ms: u16,
    ) -> Option<(Frame, Option<u8>)> {
        let mut s = self.state.lock().unwrap();
        let list = &mut s.playlist;
        let cue = list.cue.as_ref()?;
        let paused = list
            .active
            .as_ref()
            .filter(|r| r.event.run == cue.run)
            .and_then(|r| r.paused);
        let now = paused.unwrap_or(sample);
        let reason = if gate != Some(cue.gate) {
            Some("covered")
        } else if occupied {
            Some("overridden")
        } else if now.saturating_sub(cue.due) >= cue.duration {
            Some("expired")
        } else {
            None
        };
        if let Some(why) = reason {
            list.clear_cue(why, sample, self.reporter.as_ref());
            return None;
        }
        let elapsed = now.checked_sub(cue.due)?;
        let images = cue.images.clone();
        if !cue.visible {
            list.cue.as_mut()?.visible = true;
            list.note("shown", sample, self.reporter.as_ref());
        }
        let reporter = self.reporter.as_ref();
        let mut mouth = None;
        if let Some(line) = list.cue.as_mut()?.reading.as_mut() {
            if pcm.is_none() {
                list.stop_reading("narration_busy", sample, reporter);
            } else if paused.is_none()
                && let Some(out) = pcm
            {
                let first = !line.started();
                let required = elapsed + line.remaining() as u64 + u64::from(delay_ms) * 48;
                mouth = Some(line.render(out, delay_ms));
                let done = line.remaining() == 0;
                if first {
                    let cue = list.cue.as_mut()?;
                    cue.duration = cue.duration.max(required);
                    list.note("narration_started", sample, reporter);
                }
                if done {
                    list.stop_reading("narration_finished", sample + N as u64, reporter);
                }
            }
        }
        let duration = Some(list.cue.as_ref()?.duration);
        Some((
            Frame {
                reaction: None,
                images,
                elapsed,
                duration,
            },
            mouth,
        ))
    }
}

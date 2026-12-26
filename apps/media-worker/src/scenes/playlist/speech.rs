//! One synthesis per selected card, before the first take. Only bounded PCM
//! survives preparation. The frame thread never calls the speech service.
use super::{Job, Phase, Request, Room, Switcher};
#[cfg(target_os = "macos")]
use crate::apple_speech as orange_voice;
use orange_program::presenter::Voice;
use serde::Deserialize;
use std::sync::Arc;

const INVALID: &str = "invalid scene narration";
const MAX_SAMPLES: usize = 120 * 48000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Consent {
    // One-based item positions, independent of card and scene IDs.
    pub items: Vec<u8>,
    pub host_revision: Option<u64>,
}

pub(super) struct Script {
    voice: Voice,
    text: Vec<Option<String>>,
    by_item: Vec<Option<usize>>,
}

type Clip = Arc<[i16]>;
#[derive(Default)]
pub(super) struct Library {
    pub pending: Option<Arc<Script>>,
    lines: Vec<Option<Clip>>,
}

impl Library {
    #[cfg(test)]
    pub(super) fn pending_fixture() -> Self {
        Self {
            pending: Some(Arc::new(Script {
                voice: Voice::default(),
                text: vec![Some("private".into())],
                by_item: vec![Some(0), None],
            })),
            lines: Vec::new(),
        }
    }
    #[cfg(test)]
    pub(super) fn fixture() -> Self {
        let clip = Some(Arc::<[i16]>::from(vec![7000; 204000]));
        Self {
            pending: None,
            lines: vec![clip.clone(), clip],
        }
    }
    pub fn get(&self, index: u32) -> Option<Reading> {
        let clip = self.lines.get(index.checked_sub(1)? as usize)?.clone()?;
        Some(Reading {
            clip,
            cursor: 0,
            delay: None,
        })
    }
    pub fn active(&self) -> bool {
        self.pending.is_some() || !self.lines.is_empty()
    }
}

impl Request {
    pub(super) fn check_narration(&self, actor: Option<&str>) -> Result<(), &'static str> {
        let Some(consent) = &self.narration else {
            return Ok(());
        };
        if consent.items.is_empty()
            || consent.items.len() > self.items.len()
            || consent.host_revision.is_some() != actor.is_some()
        {
            return Err(INVALID);
        }
        let mut previous = 0;
        for &index in &consent.items {
            if index <= previous {
                return Err(INVALID);
            }
            previous = index;
            let Some(item) = self.items.get(usize::from(index) - 1) else {
                return Err(INVALID);
            };
            if item.cue.is_none() || item.scene.host() != actor {
                return Err(INVALID);
            }
        }
        Ok(())
    }

    pub(crate) fn speech_revision(&self) -> Option<u64> {
        self.narration.as_ref()?.host_revision
    }

    pub(super) fn stage_narration(&mut self, room: &Room) -> Result<(), &'static str> {
        let Some(approval) = &self.narration else {
            return Ok(());
        };
        let voice = if let Some(host) = room.config.speaking_host() {
            if !room.local_handoff || approval.host_revision.is_none() {
                return Err(INVALID);
            }
            let key = host.asset.content_digest().map_err(|_| INVALID)?;
            host.rundown
                .presenters
                .get(key)
                .map(|p| p.voice.clone())
                .unwrap_or_default()
        } else {
            if room.config.host().is_some() || approval.host_revision.is_some() {
                return Err(INVALID);
            }
            Voice::default()
        };
        let mut text = vec![None; self.cards.len()];
        let mut by_item = vec![None; self.items.len()];
        for &index in &approval.items {
            let pos = usize::from(index) - 1;
            let card = usize::from(self.items[pos].cue.ok_or(INVALID)?.card) - 1;
            text[card].get_or_insert_with(|| self.cards[card].text.clone());
            by_item[pos] = Some(card);
        }
        self.book.pending = Some(Arc::new(Script {
            voice,
            text,
            by_item,
        }));
        Ok(())
    }
}

impl Script {
    fn render(&self, cancelled: &impl Fn() -> bool) -> Option<Vec<Option<Clip>>> {
        let mut clips = Vec::with_capacity(self.text.len());
        for line in &self.text {
            if cancelled() {
                return None;
            }
            let clip = if let Some(text) = line {
                let pcm = orange_voice::programme_pcm_with(text, &self.voice, cancelled).ok()??;
                if pcm.is_empty() || pcm.len() > MAX_SAMPLES {
                    return None;
                }
                Some(Clip::from(pcm))
            } else {
                None
            };
            clips.push(clip);
        }
        Some(
            self.by_item
                .iter()
                .map(|index| index.and_then(|i| clips[i].clone()))
                .collect(),
        )
    }
}

impl Switcher {
    pub(super) fn prepare_narration(&self, job: &Job, active: impl Fn() -> bool) -> bool {
        let Some(script) = &job.script else {
            return true;
        };
        let cancelled =
            || {
                if !active() {
                    return true;
                }
                let state = self.state.lock().unwrap();
                !state.playlist.active.as_ref().is_some_and(|r| {
                    Arc::ptr_eq(&r.ticket, &job.ticket) && r.book.pending.is_some()
                })
            };
        let rendered = script.render(&cancelled);
        active() && self.finish_narration(job, rendered)
    }

    pub(super) fn finish_narration(&self, job: &Job, rendered: Option<Vec<Option<Clip>>>) -> bool {
        let mut state = self.state.lock().unwrap();
        let Some(run) = state
            .playlist
            .active
            .as_mut()
            .filter(|r| Arc::ptr_eq(&r.ticket, &job.ticket))
        else {
            return false;
        };
        // Handoff or operator mute may disarm the voice during synthesis.
        // In that case the already approved visual playlist can still run.
        if run.book.pending.take().is_none() {
            return true;
        }
        if let Some(lines) = rendered {
            run.book.lines = lines;
            true
        } else {
            self.end_playlist(&mut state, Phase::NarrationFailed);
            false
        }
    }

    pub fn mute_narration(&self, expected: Option<u64>) -> Result<(), &'static str> {
        let mut state = self.state.lock().unwrap();
        let sample = state.automation.clock;
        let list = &mut state.playlist;
        if let Some(run) = expected
            && list.last.is_none_or(|e| e.run != run)
        {
            return Err("playlist changed");
        }
        if let Some(run) = &mut list.active {
            run.book = Library::default();
        }
        list.stop_reading("narration_stopped", sample, self.reporter.as_ref());
        list.cue_revision += 1;
        Ok(())
    }
}

pub(super) struct Reading {
    clip: Clip,
    cursor: usize,
    delay: Option<usize>,
}

impl Reading {
    pub fn started(&self) -> bool {
        self.delay.is_some()
    }
    pub fn remaining(&self) -> usize {
        (self.clip.len() + self.delay.unwrap_or_default()).saturating_sub(self.cursor)
    }
    /// Apply the voice offset once per appearance. The mouth follows the
    /// unshifted speech timeline just like other presenter tracks.
    pub fn render<const N: usize>(&mut self, pcm: &mut [i16; N], delay_ms: u16) -> u8 {
        let delay = *self.delay.get_or_insert(usize::from(delay_ms) * 48);
        let begin = self.cursor.saturating_sub(delay).min(self.clip.len());
        let pad = delay.saturating_sub(self.cursor).min(N);
        let count = (N - pad).min(self.clip.len() - begin);
        pcm.fill(0);
        pcm[pad..pad + count].copy_from_slice(&self.clip[begin..begin + count]);
        let visual = self.cursor.min(self.clip.len());
        let end = (visual + N).min(self.clip.len());
        let power = self.clip[visual..end]
            .iter()
            .map(|v| (f32::from(*v) / 32768.).powi(2))
            .sum::<f32>();
        self.cursor += N;
        (((power / N as f32).sqrt() - 0.006) * 650.).clamp(0., 100.) as u8
    }
}

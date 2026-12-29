//! A one-use, consented recording in the local presenter lane. No storage
//! paths, scripts, provider messages or questions are accepted here.
#[cfg(test)]
mod tests;
use super::{Clip, State, Turn, Voice};
use crate::{ingest::Room, monitor};
use base64::{Engine, engine::general_purpose::STANDARD};
use orange_program::backup_voice::{self, Action, Edit, Reason, Receipt, Status};
use serde_json::json;
use std::{sync::atomic::Ordering, time::Instant};

#[derive(Default)]
pub(super) struct Slot {
    revision: u64,
    pcm: Option<Vec<i16>>,
    automatic: bool,
    last: Option<Receipt>,
}
impl Slot {
    fn consume(&mut self, reason: Reason, generation: u64) -> Option<Vec<i16>> {
        if reason == Reason::Synthesis && !self.automatic {
            return None;
        }
        let pcm = self.pcm.take()?;
        self.automatic = false;
        self.revision += 1;
        self.last = Some(Receipt {
            reason,
            generation,
            samples: pcm.len(),
        });
        Some(pcm)
    }
    fn arm(&mut self, pcm: Vec<i16>, automatic: bool) -> Result<(), &'static str> {
        if self.pcm.is_some() || self.revision >= u64::MAX - 1 {
            return Err("backup changed");
        }
        self.pcm = Some(pcm);
        self.automatic = automatic;
        self.revision += 1;
        self.last = None;
        Ok(())
    }
}

fn replacement(id: u64, pcm: Vec<i16>, deadline: Instant) -> Turn {
    Turn {
        guide: None,
        team_receipt: None,
        comment: None,
        review_required: false,
        draft_ready: false,
        approved: None,
        deadline,
        clauses: 0,
        id,
        question: None,
        ready: [Clip {
            text: String::new(),
            pcm,
        }]
        .into(),
        complete_text: Some(String::new()),
        spoken: String::new(),
        first_sample: None,
        first_audible: None,
        end_sample: 0,
    }
}

impl State {
    pub(super) fn use_backup(&mut self, id: u64) -> bool {
        let Some(turn) = self.turn.as_ref().filter(|t| {
            t.id == id
                && t.team_receipt.is_none()
                && t.comment.is_none()
                && (!t.review_required || t.approved.is_some())
                && t.first_sample.is_none()
                && t.ready.is_empty()
                && t.clauses == 0
                && t.complete_text.is_none()
                && t.spoken.is_empty()
                && Instant::now() < t.deadline
        }) else {
            return false;
        };
        let Some(pcm) = self.backup.consume(Reason::Synthesis, id) else {
            return false;
        };
        // Preserve the turn's cancellation identity and deadline. Its model
        // answer never reached the encoder and cannot enter conversation memory.
        self.turn = Some(replacement(id, pcm, turn.deadline));
        self.timings.running = None;
        true
    }
}

pub(super) fn announce(generation: u64, reason: Reason) {
    monitor::report(json!({"backup_voice_event":{"generation":generation,"reason":reason}}));
    monitor::report(
        json!({"cue":{"generation":generation,"state":"ready","backup_voice":reason,
        "draft":null,"utterance":null}}),
    );
}

impl Voice {
    pub fn backup_status(&self) -> Status {
        let s = self.state.lock().expect("live voice");
        Status {
            revision: s.backup.revision,
            generation: self.generation.load(Ordering::Acquire),
            busy: s.turn.is_some() || s.pending_stop.is_some(),
            samples: s.backup.pcm.as_ref().map_or(0, Vec::len),
            automatic: s.backup.automatic,
            last: s.backup.last,
        }
    }
}

fn decode(encoded: &str) -> Result<Vec<i16>, &'static str> {
    const INVALID: &str = "invalid backup audio";
    if encoded.len() > backup_voice::MAX_SAMPLES * 2 / 3 * 4 {
        return Err(INVALID);
    }
    let bytes = STANDARD.decode(encoded).map_err(|_| INVALID)?;
    let (samples, tail) = bytes.as_chunks::<2>();
    if !tail.is_empty() {
        return Err(INVALID);
    }
    let pcm = samples
        .iter()
        .copied()
        .map(i16::from_le_bytes)
        .collect::<Vec<_>>();
    backup_voice::validate(&pcm).map_err(|_| INVALID)?;
    Ok(pcm)
}

pub(crate) fn command(room: &Room, edit: Edit) -> Result<u64, &'static str> {
    let voice = room
        .voice
        .as_ref()
        .filter(|_| room.local_handoff && room.local_standby)
        .ok_or("backup unavailable")?;
    if matches!(edit.action, Action::Clear) {
        let mut s = voice.state.lock().expect("live voice");
        if edit.expected != s.backup.revision || s.backup.pcm.is_none() {
            return Err("backup changed");
        }
        s.backup.revision += 1;
        s.backup.pcm = None;
        s.backup.automatic = false;
        return Ok(s.backup.revision);
    }
    // Decode before taking any programme lock. Recheck all fences after the copy.
    let prepared = match edit.action {
        Action::Arm {
            approved: true,
            automatic,
            pcm,
        } => Some((decode(&pcm)?, automatic)),
        Action::Play => None,
        _ => return Err("backup approval required"),
    };
    let standby = room.standby.permit()?;
    if standby.revision() != edit.gate {
        return Err("backup changed");
    }
    let _host = room.handoff.role_command(edit.host)?;
    if prepared.is_none()
        && (!monitor::accepts_native_cues()
            || room.scenes.as_ref().is_some_and(|s| !s.host_ready())
            || (!monitor::has_sending_target() && !room.recorder.writing()))
    {
        return Err("native programme is not ready");
    }
    let mut s = voice.state.lock().expect("live voice");
    if s.backup.revision != edit.expected
        || edit.generation != voice.generation.load(Ordering::Acquire)
        || s.turn.is_some()
        || s.pending_stop.is_some()
    {
        return Err("backup changed");
    }
    if let Some((pcm, automatic)) = prepared {
        s.backup.arm(pcm, automatic)?;
    } else {
        let id = edit.generation.checked_add(1).ok_or("backup changed")?;
        let pcm = s
            .backup
            .consume(Reason::Operator, id)
            .ok_or("backup changed")?;
        voice.generation.store(id, Ordering::Release);
        s.turn = Some(replacement(id, pcm, Instant::now() + voice.wait_limit));
        announce(id, Reason::Operator);
    }
    Ok(s.backup.revision)
}

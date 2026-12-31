//! A file without network subscribers can still accept the exact picture
//! from the preceding tick. Keep one recording mix and no new video request
//! until the old call has returned or exhausted its second and final budget.
use super::*;
use crate::{encode::AudioPackets, recording::Permit};
use std::time::Duration;

pub(super) struct Pending {
    at: u64,
    permit: Permit,
    expires: Instant,
    cancelled: bool,
    pcm: Vec<i16>,
    audio: Vec<Message>,
}

#[cfg(test)]
impl Pending {
    pub(super) fn expire(&mut self) {
        self.expires = Instant::now();
    }
}

impl Lane {
    pub(in crate::native) fn file_only(&self) -> bool {
        self.role != Role::Programme
    }

    pub(super) fn stage_file(&mut self, at: u64, sound: &AudioPackets, pcm: &[i16]) -> bool {
        let Some((permit, expires)) = self.permit.take() else {
            return false;
        };
        if self.blocked.is_some()
            || self.recovering()
            || Instant::now() >= expires
            || !matches!(pcm.len(), 1600 | 1920)
        {
            return false;
        }
        // An explicitly empty private AAC list is silence, never a reason
        // to borrow network audio.
        let audio = sound.recording.as_ref().unwrap_or(&sound.stream);
        if audio.len() > 8
            || !audio.iter().all(|m| {
                matches!(m,Message::Audio(_,data)
            if (3..=2*1024*1024).contains(&data.len()) && data[0]>>4==10 && data[1]==1)
            })
        {
            return false;
        }
        self.pending = Some(Pending {
            at,
            permit,
            expires,
            cancelled: false,
            pcm: pcm.to_vec(),
            audio: audio.clone(),
        });
        self.file_waits += 1;
        true
    }

    pub(super) fn prepare_file(&mut self, feed: &Feed, cover_changed: bool) -> bool {
        if let Some(old) = self.pending.as_mut() {
            old.cancelled |= cover_changed;
            return false;
        }
        self.permit = if self.file_only() && !self.recovering() && !crate::supervisor::has_lease() {
            feed.file_permit().map(|p| (p, Instant::now() + MAX_HOLD))
        } else {
            None
        };
        true
    }

    pub(in crate::native) fn flush_file(&mut self, until: Instant, feed: &Feed, next: u64) {
        let Some(old) = self.pending.take() else {
            return;
        };
        let mut reason = Miss::Late;
        if !old.cancelled
            && !crate::supervisor::has_lease()
            && Instant::now() < old.expires
            && old.at.checked_add(old.pcm.len() as u64) == Some(next)
        {
            match self.codec.finish_previous(old.at, until.min(old.expires)) {
                Ok(packets) => {
                    if let [packet @ Message::Video(ts, data)] = packets.as_slice()
                        && *ts == (old.at / 48) as u32
                        && data.len() > 5
                        && data.len() <= 2 * 1024 * 1024
                        && matches!(data[0], 0x17 | 0x27)
                        && data[1..5] == [1, 0, 0, 0]
                        && Instant::now() <= old.expires
                        && feed.finish_file_picture(
                            &old.permit,
                            packet,
                            (old.at, &old.pcm),
                            &old.audio,
                        )
                    {
                        self.file_completed += 1;
                        return;
                    }
                }
                Err(miss) => reason = miss,
            }
        }
        // A replacement job must never be split by the old job's timeout.
        feed.abandon_file_picture(&old.permit);
        self.note_miss(reason);
    }
}

const MAX_HOLD: Duration = super::super::VIDEO_WAIT.saturating_mul(2);

//! A rehearsal never creates a publisher, platform connection or chat token.
//! Only the local scene worker with an empty immutable destination list may
//! mint a reference. Match it again on approval and every playback block.
use crate::{Room, recording::Recorder};
use std::sync::{Arc, OnceLock, Weak};

#[derive(Default)]
pub(crate) struct Gate(OnceLock<Weak<Recorder>>);

fn key(run: u64, epoch: u64) -> Option<i64> {
    if run == 0 || run > i32::MAX as u64 || epoch == 0 || epoch > u32::MAX as u64 {
        return None;
    }
    Some(((run << 32) | epoch) as i64)
}
impl Gate {
    pub(crate) fn current(&self) -> Option<i64> {
        let (run, epoch) = self.0.get()?.upgrade()?.writing_epoch()?;
        key(run, epoch)
    }
    pub(crate) fn accepts(&self, link: i64) -> bool {
        link > 0 && self.current() == Some(link)
    }
}

pub(crate) fn bind(room: &Room) {
    let Some(cards) = &room.cards else {
        return;
    };
    if !room.local_standby
        || room.config.scene.is_none()
        || !room.config.destinations.is_empty()
        || room.config.defer_publish
        || room.config.recording.is_none()
        || room.config.session.is_none()
    {
        return;
    }
    let _ = cards.practice.0.set(Arc::downgrade(&room.recorder));
    if let Some(voice) = room.voice.as_ref().filter(|_| room.local_handoff) {
        let _ = voice.practice.0.set(Arc::downgrade(&room.recorder));
    }
}

#[test]
fn only_live_recording_epochs_can_issue_a_practice_reference() {
    assert!(!Gate::default().accepts(1));
    let first = key(1, 1).unwrap();
    assert_ne!(Some(first), key(1, 2));
    assert_ne!(Some(first), key(2, 1));
    for pair in [(0, 1), (1, 0), (u64::MAX, 1), (1, u64::MAX)] {
        assert_eq!(key(pair.0, pair.1), None);
    }
}

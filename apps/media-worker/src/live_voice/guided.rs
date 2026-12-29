//! Direct operator answers with a fixed selection of approved material.
//! Execute admission and approval while holding the scene visit permit.
//! The caller holds the standby and presenter control permits.
use super::{Binding, Voice};
use crate::Room;

pub(crate) fn with_presenter<T>(
    room: &Room,
    guide: &Binding,
    gate: Option<u64>,
    host: u64,
    action: impl FnOnce(&Voice) -> Result<T, &'static str>,
) -> Result<T, &'static str> {
    let stale = "material question changed";
    if !room.local_handoff
        || !room.local_standby
        || room.config.session.is_none()
        || gate != Some(guide.standby)
        || host != guide.host
        || guide.renderer == 0
        || !crate::monitor::accepts_native_cues()
    {
        return Err(stale);
    }
    let voice = room.voice.as_ref().ok_or(stale)?;
    let run = || action(voice);
    if let Some(s) = room.scenes.as_ref() {
        s.with_host(guide.scene, guide.renderer, run)
    } else if crate::question_source(room, guide.scene, Some(guide.renderer)) {
        run()
    } else {
        Err(stale)
    }
}

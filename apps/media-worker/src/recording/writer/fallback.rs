//! One recovery attempt per approved plan, owned by the same bounded
//! writer. Nothing in this module runs on an encoder or publisher thread.
use super::{Fault, Issue, Item, Message, Phase, Recording, Result, Shared};
use crate::recording::split::Recovery;
use orange_program::recording::split::Trigger;
use std::path::PathBuf;

pub(super) struct Backup {
    pub from_part: u32,
    cause: Issue,
    target: PathBuf,
    approved: PathBuf,
}

impl Backup {
    pub fn claim(shared: &Shared, cause: Issue) -> Option<Self> {
        let event = match cause.code {
            Fault::Directory => "recording_backup_directory",
            Fault::DiskFull => "recording_backup_disk_full",
            Fault::Reserve => "recording_backup_reserve",
            Fault::SpaceUnknown => "recording_backup_unknown",
            Fault::Write => "recording_backup_write",
            Fault::Sync => "recording_backup_sync",
            _ => return None,
        };
        let mut p = shared.progress.lock().unwrap();
        let plan = &p.move_plan.as_ref()?.plan;
        if plan.trigger != Trigger::StorageFault
            || p.split.phase != Phase::Waiting
            || p.recovering()
            || p.failure.is_some()
            || p.parts == 0
            || p.parts == u32::MAX
            || p.parts != p.split.from_part
            || p.pending_pauses != 0
            || p.pending_boundaries != 0
        {
            return None;
        }
        let backup = Self {
            from_part: p.parts,
            cause,
            target: p.move_target.clone()?,
            approved: plan.canonical.clone(),
        };
        p.recovery = Some(Recovery::new(
            shared.run.as_ref().map_or(0, |v| v.0),
            cause.code,
            p.parts,
        ));
        p.writing = false;
        p.has_audio = false;
        p.latest_video_ms = None;
        p.latest_video_at = None;
        p.free_bytes = None;
        p.retention.leave_volume();
        drop(p);
        shared.event(event);
        Some(backup)
    }

    /// The previous file system may be unavailable. Resolve the approved
    /// target independently and use only that resolved path for new files.
    pub fn enter(&self, spec: &mut Recording, shared: &Shared, item: &Item) -> Result<bool> {
        match item {
            Item::Media(Message::Video(_, data), Some(h), Some(tag), _)
                if *tag == self.from_part
                    && data.starts_with(&[0x17, 1])
                    && h.audio.is_some()
                    && h.video.is_some() => {}
            Item::Media(Message::Video(..), ..) => {
                shared.progress.lock().unwrap().discard_video();
                return Ok(false);
            }
            Item::Media(..) => return Ok(false),
            _ => return Err(self.cause),
        }
        let canonical = self.target.canonicalize().map_err(|_| Fault::Directory)?;
        if canonical != self.approved
            || !canonical.is_dir()
            || spec
                .directory
                .canonicalize()
                .is_ok_and(|old| old == canonical)
        {
            return Err(Fault::Directory.into());
        }
        let p = shared.progress.lock().unwrap();
        if let Some(fault) = p.failure {
            return Err(fault);
        }
        if p.split.phase != Phase::Queued || !p.recovering() {
            return Err(self.cause);
        }
        spec.directory = canonical;
        Ok(true)
    }
}

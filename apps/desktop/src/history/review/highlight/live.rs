//! Live review never invokes the platform file picker or copies the recording mix.
use super::{Done, Ordering, Panel, Path, PathBuf, Revision, egui, io};
use orange_program::recording::{MAX_RESERVE_MIB, MIB, MIN_RESERVE_MIB};
use orange_sessions::storage::available;

fn room(free: Option<u64>, reserve_mib: u32, remaining: u64) -> bool {
    if !(MIN_RESERVE_MIB..=MAX_RESERVE_MIB).contains(&reserve_mib) {
        return false;
    }
    // Leave the recording reserve intact. The extra space covers fragment
    // metadata and packet size changes in the bounded replay window.
    free.is_some_and(|bytes| bytes.saturating_sub(remaining) >= (u64::from(reserve_mib) + 4) * MIB)
}

fn current(source: &Path, revision: Revision) -> bool {
    source.symlink_metadata().is_ok_and(|m| m.is_file())
        && Revision::read(source).ok() == Some(revision)
}

impl Panel {
    pub(super) fn export_live(&mut self, ctx: &egui::Context, source: PathBuf, reserve_mib: u32) {
        let Some(plan) = self.prepared.take() else {
            return;
        };
        self.spawn(ctx, true, move |signal| {
            let revision = plan.revision();
            let changed = || io::Error::other("回放已变化，请重新打开");
            let parent = source
                .parent()
                .filter(|p| p.is_absolute())
                .ok_or_else(changed)?;
            if !current(&source, revision) {
                return Err(changed());
            }
            let space = || io::Error::other("无法保证录像预留空间，请稍后从场次记录导出");
            if !room(available(parent), reserve_mib, plan.summary().payload_bytes) {
                return Err(space());
            }
            let mut id = [0; 8];
            getrandom::fill(&mut id).map_err(|_| io::Error::other("生成文件名失败"))?;
            let dest = parent.join(format!(
                "Orange-silent-highlight-{:016x}.mp4",
                u64::from_le_bytes(id)
            ));
            let mut last = 0;
            let mut failure = None;
            let result = plan.save_silent(&dest, |done, total| {
                if signal.cancelled() {
                    return true;
                }
                signal
                    .percent
                    .store((done * 100 / total.max(1)) as u8, Ordering::Relaxed);
                if done - last >= 4 * MIB || (done == total && last != done) {
                    last = done;
                    if !current(&source, revision) {
                        failure = Some(changed());
                    } else if !room(available(parent), reserve_mib, total - done) {
                        failure = Some(space());
                    }
                }
                failure.is_some()
            });
            if let Some(error) = failure {
                return Err(error);
            }
            Ok(Done::Saved(dest, result?))
        });
    }
}

#[test]
fn preserve_the_live_recording_reserve_even_when_the_clip_would_fit() {
    assert!(room(Some(1088 * MIB), 1024, 60 * MIB));
    assert!(!room(Some(1088 * MIB - 1), 1024, 60 * MIB));
    assert!(!room(None, 32, MIB));
    assert!(!room(Some(u64::MAX), 0, MIB));
    assert!(!room(Some(u64::MAX), u32::MAX, MIB));
}

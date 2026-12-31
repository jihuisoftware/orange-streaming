//! Read one completed replay on the operator's machine. No requests are
//! forwarded to the media worker and no playback device can be opened.
use super::{Player, Result, egui};
use orange_program::recording::recovery::clip::Revision;
use orange_sessions::clips::Clip;
use std::path::Path;

const CHANGED: &str = "回放已移动或发生变化，请关闭预览并核对文件。";

pub(super) struct Guard {
    bytes: u64,
    revision: Option<Revision>,
}

impl Guard {
    // Run off the UI thread, including for paused seeks and waveform reads.
    pub(super) fn check(&mut self, path: &Path, sound: bool) -> Result<()> {
        if sound {
            return Err("直播期间的即时回放只能静音查看。");
        }
        let meta = path.symlink_metadata().map_err(|_| CHANGED)?;
        if !meta.is_file() || meta.len() != self.bytes {
            return Err(CHANGED);
        }
        let current = Revision::read(path).map_err(|_| CHANGED)?;
        if *self.revision.get_or_insert(current) != current {
            return Err(CHANGED);
        }
        Ok(())
    }
}

pub(in crate::history) struct Replay {
    pub(in crate::history) clip: Clip,
    player: Result<Player>,
}

impl Replay {
    pub(in crate::history) fn open(ctx: &egui::Context, clip: Clip) -> Self {
        let guard = Guard {
            bytes: clip.bytes,
            revision: None,
        };
        let player = Player::start((&clip.path).into(), ctx.clone(), None, None, Some(guard));
        Self { clip, player }
    }

    pub(in crate::history) fn window(
        &mut self,
        ui: &egui::Ui,
        session: &str,
        reserve_mib: Option<u32>,
    ) -> bool {
        let ctx = ui.ctx();
        // Recording actions start at the left of the room panel, but the
        // independent studio puts them in a dock on the right.
        let area = ctx.content_rect();
        let x = if ui.max_rect().left() < area.center().x {
            (area.right() - 500.).max(area.left())
        } else {
            area.left() + 18.
        };
        let mut open = true;
        egui::Window::new(format!("即时回放 #{} · 仅本机静音预览", self.clip.number))
            .id(egui::Id::new(("live-replay", session, self.clip.run)))
            .open(&mut open)
            .collapsible(false)
            .default_pos(egui::pos2(x, area.top() + 32.))
            .default_width(460.)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.weak("录像可能包含未推流的内容。共享屏幕时请避开此窗口。");
                ui.push_id(self.clip.number, |ui| match &mut self.player {
                    Ok(p) => p.controls(ui, super::View::LiveReplay(reserve_mib)),
                    Err(reason) => {
                        ui.colored_label(ui.visuals().error_fg_color, *reason);
                    }
                });
            });
        open
    }

    #[cfg(all(test, any(windows, target_os = "macos")))]
    pub(crate) fn observation(&self) -> serde_json::Value {
        let p = self.player.as_ref().unwrap();
        let s = p.state.lock().unwrap();
        assert!(s.error.is_none(), "{:?}", s.error);
        assert!(!p.request.sound);
        let rgb = s
            .image
            .as_ref()
            .map(|image| image.get_pixel(image.width() / 2, image.height() / 2).0);
        serde_json::json!({"number":self.clip.number,"sample":s.at,"rgb":rgb,
            "paused":p.request.paused,"ended":s.ended,"muted":!p.request.sound,
            "peak":s.peak,"waveform":s.window.as_ref().map(|w|w.peaks.len())})
    }
}

#[test]
fn replay_rejects_sound_missing_files_size_changes_and_new_revisions() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("saved.mp4");
    let mut guard = Guard {
        bytes: 4,
        revision: None,
    };
    assert_eq!(guard.check(&path, false), Err(CHANGED));
    std::fs::write(&path, b"test").unwrap();
    assert!(guard.check(&path, true).is_err());
    guard.check(&path, false).unwrap();
    guard.check(&path, false).unwrap();
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000))
        .unwrap();
    assert_eq!(guard.check(&path, false), Err(CHANGED));
    file.set_len(5).unwrap();
    guard.revision = None;
    assert_eq!(guard.check(&path, false), Err(CHANGED));
}

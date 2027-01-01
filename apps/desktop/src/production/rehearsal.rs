//! Keep unsubmitted platform credentials in the window while rehearsing.
//! All output consumers, including preflight, chat and background handoff,
//! see only the active destinations.
use super::{Panel, egui};

impl Panel {
    pub(super) fn rehearsing(&self) -> bool {
        !self.parked.is_empty()
    }

    fn set_rehearsal(&mut self, local: bool) {
        if self.busy() || self.rehearsing() == local || (local && self.destinations.is_empty()) {
            return;
        }
        self.review = None;
        #[cfg(any(windows, target_os = "macos"))]
        self.saved_targets.cancel();
        self.note.clear();
        if let Some(recording) = &mut self.recording {
            recording.keep_recent = None;
        }
        if local {
            self.parked = std::mem::take(&mut self.destinations);
        } else {
            self.destinations = std::mem::take(&mut self.parked);
        }
    }

    pub(super) fn rehearsal_switch(&mut self, ui: &mut egui::Ui) {
        if self.rehearsing() {
            ui.strong(format!("仅录不推 · 已暂存 {} 路目标", self.parked.len()));
            ui.label("暂存仅在当前窗口有效。切换房间或关闭窗口后需重新填写或载入目标。");
            if !self.external {
                ui.weak("排练按录像混音写入。请另行检查调音台的推流通道。");
            }
            if ui
                .button("恢复推流设置")
                .on_hover_text("恢复目标后需重新检查并确认，点击不会开播")
                .clicked()
            {
                self.set_rehearsal(false);
                self.note = "已恢复目标。请逐路核对画幅、平台与声音，再检查本场设置。".into();
            }
        } else if !self.destinations.is_empty()
            && ui
                .button("仅录不推，保留目标")
                .on_hover_text("按所选录像画幅排练，不连接推流目标。切换后需重新检查。")
                .clicked()
        {
            self.set_rehearsal(true);
        }
    }

    pub(super) fn first_show(&self, ui: &mut egui::Ui) {
        ui.collapsing("首次开播指南", |ui| {
            if self.external {
                ui.strong("1  准备上游节目");
                ui.label("先在上游检查画面和声音，输出 H.264 视频与 AAC 音频。此模式由上游切场、插播和静音。");
            } else {
                ui.strong("1  检查画面与声音");
                ui.label("添加窗口或媒体，核对预览。在调音台分别查看录像和推流通道，确认没有意外采入的通知声。");
            }
            ui.strong("2  录像排练");
            ui.label("选择录像目录和 MP4。已有目标时先点「仅录不推，保留目标」。检查本场设置，确认推流目标为零后再启动。");
            if self.external {
                ui.label("在上游填入本场接流地址和接流码，启动发送。正式开播需使用重新生成的接流码。");
            } else {
                ui.label("用「切到预览」排练切场。已启用虚拟主持时，可输入手动插播内容，点「直接播报」。");
            }
            ui.label("结束本场并确认，到「场次与录像」回放。");
            ui.strong("3  正式推流");
            ui.label("恢复或添加推流目标，核对平台与推流码。不录像时点「取消录像」。");
            if !self.external {
                ui.label("如需角色，再次勾选「本场启用主持」。核对推流通道，确认没有遗漏麦克风或节目声音。");
            }
            ui.label("重新检查并确认后，打开各平台播放器核对音画。");
            ui.strong("4  下播");
            ui.label("点「结束本场」并确认，等待录像收尾。核对各平台是否已结束，再查看场次记录。");
        });
    }
}

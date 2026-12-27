//! Confirm picture and media together. Never replace a chosen fade with
//! the default level when a poll changes the capability or the mix.
use eframe::egui;
use orange_program::{
    mix::media_fade::{MAX_MS, percent},
    team::{LiveCue, media_fade::Edit, multiview::Controls},
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Held,
    Silent,
    Fade,
}

pub(in crate::team) enum Decision {
    Wait,
    Cancel,
    Confirm(LiveCue),
}

pub(in crate::team) struct Return {
    scene: u64,
    mix: Option<u64>,
    mode: Option<Mode>,
    target: u8,
    ms: u16,
}
impl Return {
    fn mix(c: &Controls) -> Option<u64> {
        c.media_fade
            .filter(|_| c.media_return)
            .map(|s| s.reading.revision)
    }
    pub(in crate::team) fn new(c: &Controls) -> Self {
        let mix = Self::mix(c);
        Self {
            scene: c.scene.revision,
            mix,
            mode: mix.is_none().then_some(Mode::Held),
            target: 25,
            ms: 1000,
        }
    }
    pub(in crate::team) fn matches(&self, c: &Controls) -> bool {
        let s = c.scene;
        s.backup
            && s.revision == self.scene
            && !s.pending
            && s.blocked_by.is_none()
            && (!c.media_return || c.media_fade.is_some())
            && self.mix == Self::mix(c)
    }
    fn choice(&self, c: &Controls, fresh: Option<Instant>) -> Option<LiveCue> {
        let mode = self.mode?;
        if let Some(revision) = self.mix {
            let (target, fade_ms) = if mode == Mode::Silent {
                (0, 0)
            } else {
                (self.target, self.ms)
            };
            let edit = Edit {
                scene_revision: self.scene,
                revision,
                target,
                fade_ms,
            };
            if fresh.is_none_or(|t| t.elapsed() >= Duration::from_secs(3))
                || !c.media_fade?.allows_return(c.scene, edit)
            {
                return None;
            }
            if mode != Mode::Held {
                return Some(LiveCue::ReturnMedia { edit });
            }
        }
        Some(LiveCue::SwitchScene {
            expected: self.scene,
            backup: false,
        })
    }
    pub(in crate::team) fn show(
        &mut self,
        ui: &mut egui::Ui,
        c: &Controls,
        fresh: Option<Instant>,
    ) -> Decision {
        if !self.matches(c) {
            return Decision::Cancel;
        }
        ui.label("主场景将从当前进度恢复。请先核对画面和声音。");
        if self.mix.is_some()
            && let Some(s) = c.media_fade
        {
            let level = percent(s.reading.current);
            ui.horizontal_wrapped(|ui| {
                ui.label("恢复时的素材音量");
                ui.selectable_value(
                    &mut self.mode,
                    Some(Mode::Held),
                    format!("沿用 {level:.1}%"),
                );
                ui.selectable_value(&mut self.mode, Some(Mode::Silent), "保持素材静音");
                ui.selectable_value(&mut self.mode, Some(Mode::Fade), "从静音淡入");
            });
            match self.mode {
                Some(Mode::Fade) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("淡入至");
                        ui.add(
                            egui::DragValue::new(&mut self.target)
                                .range(1..=100)
                                .suffix("%"),
                        );
                        for n in [25, 50, 100] {
                            ui.selectable_value(&mut self.target, n, format!("{n}%"));
                        }
                        ui.label("用时");
                        ui.add(
                            egui::DragValue::new(&mut self.ms)
                                .range(1..=MAX_MS)
                                .speed(20.)
                                .suffix(" ms"),
                        );
                        for (ms, label) in [(500, "半秒"), (1000, "1 秒"), (3000, "3 秒")] {
                            ui.selectable_value(&mut self.ms, ms, label);
                        }
                    });
                    ui.label(format!(
                        "恢复首帧从静音开始，{} ms 后达到 {}%。",
                        self.ms, self.target
                    ));
                }
                Some(Mode::Silent) => {
                    ui.label("恢复画面后素材保持静音，可在中控另行调高。");
                }
                Some(Mode::Held) => {
                    ui.label(format!("恢复首帧直接使用 {level:.1}% 的素材音量。"));
                }
                None => {
                    ui.label("请选择恢复时的素材音量。");
                }
            }
            ui.weak("所有推流画幅同时生效。只控制素材和测试音，麦克风、系统声音和主持语音仍按原设置恢复。");
        }
        let cue = self.choice(c, fresh);
        if cue.is_none() && self.mode.is_some() {
            ui.weak("正在等待最新的备用状态与素材音量。");
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(cue.is_some(), egui::Button::new("确认恢复主场景"))
                .clicked()
                && let Some(cue) = cue
            {
                return Decision::Confirm(cue);
            }
            if ui.button("取消恢复").clicked() {
                return Decision::Cancel;
            }
            Decision::Wait
        })
        .inner
    }
}

//! Edit the local programme's two caption styles without changing its
//! saved rundown, interrupting playback or sending rehearsal text.
#[cfg(test)]
mod tests;
use super::{Canvas, Editor, Position, controls, egui};
use orange_program::captions::live::{Edit, Settings, Status};

struct Draft {
    session: String,
    revision: u64,
    pending: bool,
    settings: Settings,
}
#[derive(Default)]
pub(crate) struct Panel {
    draft: Option<Draft>,
    preview: Editor,
}
impl Panel {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        status: Option<Status>,
        enabled: bool,
    ) -> Option<Edit> {
        let (Some(session), Some(state)) = (session, status.filter(|s| s.valid())) else {
            *self = Self::default();
            return None;
        };
        if self.draft.as_ref().is_none_or(|d| d.session != session) {
            self.preview = Editor::default();
            self.draft = None;
        }
        if self
            .draft
            .as_ref()
            .is_some_and(|d| d.revision > state.revision)
        {
            ui.weak("等待最新字幕设置");
            return None;
        }
        if self
            .draft
            .as_ref()
            .is_none_or(|d| d.revision != state.revision || d.pending != state.pending)
        {
            self.draft = Some(Draft {
                session: session.into(),
                revision: state.revision,
                pending: state.pending,
                settings: state.active,
            });
        }
        let draft = &mut self.draft.as_mut()?.settings;
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut self.preview.open, "直播字幕");
            if state.pending {
                ui.spinner();
                ui.label("等待节目帧应用");
            } else if let Some(at) = state.sample_48k {
                ui.weak(format!(
                    "排版 v{} · 节目 {:.2} 秒生效",
                    state.revision,
                    at as f64 / 48000.
                ));
            }
            if !state.active.landscape.speech || !state.active.portrait.speech {
                ui.weak(
                    match (state.active.landscape.speech, state.active.portrait.speech) {
                        (false, false) => "横竖屏播报字幕已隐藏",
                        (false, true) => "横屏播报字幕已隐藏",
                        _ => "竖屏播报字幕已隐藏",
                    },
                );
            }
            if *draft != state.active && !state.pending {
                ui.strong("有未应用的修改");
            }
        });
        if !self.preview.open {
            self.preview.previews = Default::default();
            return None;
        }
        ui.push_id(("live-caption-layout", session, state.revision), |ui| {
            ui.group(|ui| {
                ui.weak("只改本场字幕与商品标题。真人接管时隐藏，净版录像不显示。");
                ui.add_enabled_ui(enabled && !state.pending, |ui| {
                    edit_views(ui, &mut self.preview, draft, state)
                })
                .inner
            })
            .inner
        })
        .inner
    }
}

fn edit_views(
    ui: &mut egui::Ui,
    preview: &mut Editor,
    draft: &mut Settings,
    state: Status,
) -> Option<Edit> {
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut preview.canvas, Canvas::Landscape, "横屏字幕");
        ui.selectable_value(&mut preview.canvas, Canvas::Portrait, "竖屏字幕");
    });
    let canvas = preview.canvas;
    let view = match canvas {
        Canvas::Landscape => &mut draft.landscape,
        Canvas::Portrait => &mut draft.portrait,
    };
    ui.push_id(canvas.key(), |ui| {
        ui.checkbox(&mut view.speech, "显示播报文字");
        controls(ui, &mut view.style);
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button("复制到另一画幅").clicked() {
            match canvas {
                Canvas::Landscape => draft.portrait = draft.landscape,
                Canvas::Portrait => draft.landscape = draft.portrait,
            }
        }
        if ui.button("隐藏两屏字幕和标题").clicked() {
            draft.hide();
        }
        if ui.button("恢复开播排版").clicked() {
            *draft = state.original;
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("示例预览 · 720p");
        ui.selectable_value(&mut preview.card, None, "无卡片");
        ui.selectable_value(&mut preview.card, Some(Position::Upper), "上方卡片");
        ui.selectable_value(&mut preview.card, Some(Position::Lower), "下方卡片");
    });
    ui.add(
        egui::Slider::new(&mut preview.progress, 0..=100)
            .text("示例进度")
            .suffix("%"),
    );
    let line = "欢迎来到直播间。今天我们为大家介绍随行水杯的容量和使用方法。";
    preview.compare(ui, *draft, line, "随行水杯");
    for c in [Canvas::Landscape, Canvas::Portrait] {
        let v = draft.view(c);
        let shown = |b: bool| if b { "显示" } else { "隐藏" };
        ui.weak(format!(
            "{} · 文字{} · 标题{} · 字号 {} · {} 行",
            c.label(),
            shown(v.speech),
            shown(v.style.show_title),
            v.style.size,
            v.style.lines
        ));
    }
    let edit = Edit {
        expected: state.revision,
        settings: *draft,
    };
    let mut command = None;
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(state.allows(edit), egui::Button::new("应用本场字幕"))
            .clicked()
        {
            command = Some(edit);
        }
        if ui
            .add_enabled(*draft != state.active, egui::Button::new("放弃调整"))
            .clicked()
        {
            *draft = state.active;
        }
    });
    ui.weak("两个画幅一起应用，持续到下次调整或本场结束。示例和卡片仅供预览。");
    command
}

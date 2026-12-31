//! This tool reads the rendered draft only. A click applies one undoable
//! colour edit. A stale layer, canvas change or loss of focus cancels it.
use super::{Canvas, Layer, Preview, Scene, egui};
use std::collections::BTreeMap;

struct Selection {
    scene: u32,
    canvas: Canvas,
    layer: Layer,
}

#[derive(Default)]
pub(super) struct Picker {
    selection: Option<Selection>,
    notice: Option<&'static str>,
}

impl Picker {
    pub fn active(&self) -> bool {
        self.selection.is_some()
    }

    pub fn begin(&mut self, scene: u32, canvas: Canvas, layer: &Layer) {
        self.selection = Some(Selection {
            scene,
            canvas,
            layer: layer.clone(),
        });
        self.notice = None;
    }

    pub fn retain(&mut self, scene: &Scene, canvas: Canvas, id: Option<u32>, ctx: &egui::Context) {
        if let Some(s) = &self.selection
            && (s.scene != scene.id
                || s.canvas != canvas
                || id != Some(s.layer.id)
                || s.layer.locked
                || !scene.layers.contains(&s.layer)
                || ctx.input(|i| !i.focused || i.key_pressed(egui::Key::Escape)))
        {
            *self = Self::default();
        }
    }

    pub fn controls(&mut self, ui: &mut egui::Ui) {
        if let Some(s) = &self.selection {
            ui.strong(format!(
                "白平衡 · {} · 图层 #{}",
                s.canvas.label(),
                s.layer.id
            ));
            ui.label("在节目草稿上点选一块应为中性灰的区域。取样范围为 5 × 5 像素，请避开高光、阴影、遮挡和其他图层。");
            if let Some(msg) = self.notice {
                ui.colored_label(ui.visuals().warn_fg_color, msg);
            }
            if ui.button("取消取样").clicked() {
                *self = Self::default();
            }
        }
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        scene: &mut Scene,
        preview: &Preview,
        issues: &BTreeMap<u32, &'static str>,
    ) -> bool {
        let Some(s) = &self.selection else {
            return false;
        };
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if !response.clicked() {
            return false;
        }
        let Some(point) = response.interact_pointer_pos() else {
            return false;
        };
        if !response.rect.contains(point) || !response.rect.is_positive() {
            return false;
        }
        if issues.contains_key(&s.layer.id) {
            self.notice = Some("来源暂不可用，请等待画面恢复。");
            return false;
        }
        let [w, h] = preview.mixer.size();
        let offset = (point - response.rect.min) / response.rect.size();
        let position = [
            (offset.x * w as f32) as usize,
            (offset.y * h as f32) as usize,
        ];
        match preview
            .mixer
            .neutral_balance(s.layer.id, position, &preview.pixels)
        {
            Ok(balance) => {
                let Some(layer) = scene
                    .layers
                    .iter_mut()
                    .find(|l| **l == s.layer && !l.locked)
                else {
                    return false;
                };
                layer.layout_mut(s.canvas).effects.balance = balance;
                *self = Self::default();
                true
            }
            Err(msg) => {
                self.notice = Some(msg);
                false
            }
        }
    }
}

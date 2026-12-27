//! Select on the actual composited preview. Do not upload a second,
//! unmasked texture to the editor. A cancelled gesture never edits a draft.
use super::{Canvas, Compositor, Layer, Rect, Scene, egui, rect_controls};
use orange_program::scene::privacy::{MAX_MASKS, View};

enum Gesture {
    Add,
    Replace(usize),
}
struct Selection {
    scene: u32,
    canvas: Canvas,
    layer: Layer,
    replace: Gesture,
    drag: Option<(View, egui::Rect, egui::Pos2)>,
}

#[derive(Default)]
pub(super) struct Panel {
    tool: Option<Selection>,
    notice: Option<&'static str>,
}

impl Panel {
    pub fn active(&self) -> bool {
        self.tool.is_some()
    }

    pub fn retain(&mut self, scene: &Scene, canvas: Canvas, id: Option<u32>, ctx: &egui::Context) {
        if let Some(t) = &self.tool
            && (t.scene != scene.id
                || t.canvas != canvas
                || id != Some(t.layer.id)
                || !scene.layers.contains(&t.layer)
                || ctx.input(|i| !i.focused || i.key_pressed(egui::Key::Escape)))
        {
            self.tool = None;
        }
    }

    pub fn controls(
        &mut self,
        ui: &mut egui::Ui,
        scene: &mut Scene,
        id: u32,
        canvas: Canvas,
    ) -> bool {
        let Some(index) = scene
            .layers
            .iter()
            .position(|l| l.id == id && l.supports_masks())
        else {
            return false;
        };
        let inherited = scene.masks_for(&scene.layers[index]);
        let layer = &mut scene.layers[index];
        let shared = inherited.len().saturating_sub(layer.masks.len());
        let title = if inherited.is_empty() {
            "局部遮挡".to_owned()
        } else {
            format!("局部遮挡 · 生效 {} 处", inherited.len())
        };
        let mut begin = None;
        egui::CollapsingHeader::new(title)
            .id_salt(("blackouts", scene.id, id))
            .show(ui,|ui|{
                ui.weak("区域跟随原始画面，横竖屏共用。画面内容或窗口尺寸变化后请重新核对。切到节目后才影响观众。");
                if layer.slideshow().is_some(){
                    ui.weak("本层遮挡应用于全部图片。其他图层的遮挡只在对应原图上生效，请逐张核对。");
                }
                if shared>0 {
                    ui.weak(format!("另有 {shared} 处来自本场景相同来源的其他图层。移除或更换该图层可能解除遮挡。"));
                }
                ui.add_enabled_ui(!layer.locked,|ui|{
                    if self.active(){
                        ui.strong(format!("在预览画布拖动，框选图层 #{id} 的遮挡区域"));
                        if ui.small_button("取消框选").clicked(){self.tool=None;}
                    }else{
                        begin=Self::edit(ui,layer,canvas,inherited,shared);
                    }
                });
                if let Some(msg)=self.notice {
                    ui.colored_label(ui.visuals().warn_fg_color,msg);
                }
                ui.weak("请为边缘留出余量。遮挡不会删除原始素材，也不会屏蔽字幕或音轨。");
            });
        if let Some(replace) = begin {
            self.tool = Some(Selection {
                scene: scene.id,
                canvas,
                layer: layer.clone(),
                replace,
                drag: None,
            });
            self.notice = None;
            return true;
        }
        false
    }

    fn edit(
        ui: &mut egui::Ui,
        layer: &mut Layer,
        canvas: Canvas,
        inherited: Vec<Rect>,
        shared: usize,
    ) -> Option<Gesture> {
        let layout = layer.layout(canvas);
        let visible = layout.visible && layout.opacity != 0;
        let mut begin = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    layer.masks.len() < MAX_MASKS && visible,
                    egui::Button::new("在画布框选"),
                )
                .clicked()
            {
                begin = Some(Gesture::Add);
            }
            for (label, rect) in [
                (
                    "遮挡上沿",
                    Rect {
                        h: 120,
                        ..Rect::FULL
                    },
                ),
                ("遮挡全部", Rect::FULL),
            ] {
                if ui
                    .add_enabled(layer.masks.len() < MAX_MASKS, egui::Button::new(label))
                    .clicked()
                {
                    layer.masks.push(rect);
                }
            }
            ui.weak(format!("{} / {MAX_MASKS}", layer.masks.len()));
        });
        if shared > 0
            && ui
                .add_enabled(
                    inherited.len() <= MAX_MASKS,
                    egui::Button::new("把同源遮挡也保存到本层"),
                )
                .clicked()
        {
            layer.masks = inherited;
        }
        let mut remove = None;
        for (n, zone) in layer.masks.iter_mut().enumerate() {
            ui.push_id(n, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("区域 {} · 原图千分比", n + 1));
                    if ui
                        .add_enabled(visible, egui::Button::new("重新框选").small())
                        .clicked()
                    {
                        begin = Some(Gesture::Replace(n));
                    }
                    if ui.small_button("移除区域").clicked() {
                        remove = Some(n);
                    }
                });
                rect_controls(ui, "区域", zone);
            });
        }
        if let Some(n) = remove {
            layer.masks.remove(n);
        }
        begin
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        res: &egui::Response,
        scene: &mut Scene,
        mixer: &Compositor,
    ) -> bool {
        let Some(selection) = &mut self.tool else {
            return false;
        };
        let Some(view) = mixer.mask_view(selection.layer.id) else {
            ui.weak("未取得该层画面，请检查来源或按 Esc 取消框选。");
            if selection.drag.is_some() {
                self.tool = None;
                self.notice = Some("来源已中断，未添加遮挡。");
            }
            return false;
        };
        let [w, h] = mixer.size();
        let scale = res.rect.size() / egui::vec2(w as f32, h as f32);
        let point = |x, y| res.rect.min + egui::vec2(x as f32, y as f32) * scale;
        let bounds = egui::Rect::from_min_max(
            point(view.left, view.top),
            point(view.left + view.width, view.top + view.height),
        );
        let accent = egui::Color32::from_rgb(255, 177, 60);
        ui.painter()
            .rect_stroke(bounds, 0., (2., accent), egui::StrokeKind::Inside);
        if res.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if res.drag_started()
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            selection.drag = Some((view, res.rect, origin));
        }
        let mut done = false;
        if let Some((prior, area, origin)) = selection.drag {
            if prior != view || area != res.rect {
                self.notice = Some("来源尺寸或预览布局已变化，请重新框选。");
                self.tool = None;
                return false;
            }
            if let Some(pos) = res
                .interact_pointer_pos()
                .or_else(|| ui.input(|i| i.pointer.latest_pos()))
            {
                let rect = egui::Rect::from_two_pos(origin, pos).intersect(bounds);
                if rect.is_positive() {
                    ui.painter().rect_filled(rect, 0., egui::Color32::BLACK);
                    ui.painter()
                        .rect_stroke(rect, 0., (1.5, accent), egui::StrokeKind::Inside);
                    if res.drag_stopped() {
                        let a = (rect.min - area.min) / scale;
                        let b = (rect.max - area.min) / scale;
                        if let Some(mask) = view.selection([
                            a.x.floor() as usize,
                            a.y.floor() as usize,
                            b.x.ceil() as usize,
                            b.y.ceil() as usize,
                        ]) && let Some(l) =
                            scene.layers.iter_mut().find(|l| **l == selection.layer)
                            && !l.locked
                        {
                            if let Gesture::Replace(n) = selection.replace {
                                // Keep the old blackout on screen until the new box is final.
                                if let Some(old) = l.masks.get_mut(n) {
                                    *old = mask;
                                    done = true;
                                }
                            } else if l.masks.len() < MAX_MASKS {
                                l.masks.push(mask);
                                done = true;
                            }
                        }
                    }
                }
            }
            if res.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
                self.notice = (!done).then_some("未选中可见画面，请重新框选。");
                self.tool = None;
            }
        }
        ui.weak("框选遮挡区域 · 拖动框选，按 Esc 取消。");
        done
    }
}

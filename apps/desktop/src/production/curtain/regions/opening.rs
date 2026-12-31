//! The setup editor owns only the draft rectangle and unconfirmed imports.
//! Changes to the actual opening selection enter the normal preflight snapshot.
use super::{Canvas, Change, LIMIT, Masks, Panel, Rect, TOP, area, egui};

#[derive(Default)]
pub(in crate::production::curtain) struct Setup {
    editor: Panel,
    remove: Option<(Canvas, Rect)>,
}

impl Setup {
    pub(in crate::production::curtain) fn show(
        &mut self,
        ui: &mut egui::Ui,
        masks: &mut Masks,
        preview: Option<(Canvas, egui::TextureId)>,
    ) {
        let section=egui::CollapsingHeader::new("开场局部遮挡").id_salt("opening-regions").show(ui,|ui|{
            ui.weak("从第一帧覆盖固定区域，包含净版录像。仅本次窗口沿用，切场后保持。请分别核对横竖屏。");
            self.editor.files.show(ui,masks,true,true);
            if self.editor.files.pending.is_some(){
                self.remove=None;
                self.review_import(ui,masks);
                return;
            }
            if self.editor.files.busy(){return;}
            let editor=&mut self.editor;
            let old=editor.canvas;
            ui.horizontal_wrapped(|ui|{
                ui.selectable_value(&mut editor.canvas,Canvas::Landscape,"横屏开场");
                ui.selectable_value(&mut editor.canvas,Canvas::Portrait,"竖屏开场");
            });
            let side=editor.canvas;
            if old!=side{
                editor.draft=TOP;
                editor.both=false;
                editor.origin=None;
                self.remove=None;
            }
            let texture=preview.filter(|(canvas,_)|*canvas==side).map(|(_,id)|id);
            editor.draw(ui,texture,masks,true);
            if let Some((canvas,rect))=self.remove {
                if let Some(index)=masks.rows(canvas).iter().position(|r|*r==rect) {
                    ui.strong(format!("下次开场将不再覆盖 {} 第 {} 处。",canvas.label(),index+1));
                    if ui.button("确认移除开场遮挡").clicked(){
                        masks.apply(Change::Remove{canvas,rect});
                        self.remove=None;
                    }
                    if ui.button("保留开场遮挡").clicked() || ui.input(|i|i.key_pressed(egui::Key::Escape)){self.remove=None;}
                }else{self.remove=None;}
                return;
            }
            editor.fields(ui);
            ui.checkbox(&mut editor.both,"同时加入另一画幅");
            let edit=Change::Add{canvas:side,both:editor.both,rect:editor.draft};
            let title=if editor.both{"加入两幅开场遮挡"}else{"加入开场遮挡"};
            if ui.add_enabled(masks.accepts(edit)&&editor.origin.is_none(),egui::Button::new(title)).clicked(){
                masks.apply(edit);
            }
            ui.weak(format!("每个画幅最多 {LIMIT} 处。设置遮挡的画幅需要配置录像或推流输出。"));
            for (i,&rect) in masks.rows(side).iter().enumerate(){
                ui.horizontal_wrapped(|ui|{
                    ui.label(format!("#{} · 左 {} 上 {} 宽 {} 高 {}",i+1,rect.x,rect.y,rect.w,rect.h));
                    if ui.button(format!("移除开场第 {} 处…",i+1)).clicked(){self.remove=Some((side,rect));}
                });
            }
        });
        if section.body_returned.is_none() {
            self.remove = None;
            self.editor.origin = None;
        }
        if self.editor.files.pending.is_some() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "待核对的方案尚未生效，检查和开场只使用已加入的遮挡。",
            );
        }
    }

    fn review_import(&mut self, ui: &mut egui::Ui, masks: &mut Masks) {
        let incoming = self.editor.files.pending.as_ref().unwrap();
        ui.strong("核对遮挡方案");
        ui.label(format!("文件 · {}", incoming.summary()));
        ui.label(format!("当前 · {}", masks.summary()));
        let merged = masks.merged(incoming);
        if let Ok(after) = &merged {
            ui.label(format!("合并后 · {}", after.summary()));
            ui.weak("黑色为已设置，橙色为新增。相同区域只保留一处。确认前不改变开场设置。");
            let h = (ui.available_width() / 2.6).clamp(48., 190.);
            ui.horizontal_wrapped(|ui| {
                for side in [Canvas::Landscape, Canvas::Portrait] {
                    let (w, height) = side.size();
                    let size = egui::vec2(h * w as f32 / height as f32, h);
                    let (frame, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    let p = ui.painter_at(frame);
                    p.rect_filled(frame, 0., egui::Color32::from_rgb(80, 99, 116));
                    for r in after.rows(side) {
                        let color = if masks.rows(side).contains(r) {
                            egui::Color32::BLACK
                        } else {
                            egui::Color32::from_rgb(255, 159, 56)
                        };
                        p.rect_filled(area(frame, *r), 0., color);
                    }
                }
            });
        } else if let Err(reason) = &merged {
            ui.colored_label(ui.visuals().warn_fg_color, *reason);
        }
        for side in [Canvas::Landscape, Canvas::Portrait] {
            for r in incoming.rows(side) {
                ui.label(format!(
                    "{} · 左 {} 上 {} 宽 {} 高 {}",
                    side.label(),
                    r.x,
                    r.y,
                    r.w,
                    r.h
                ));
            }
        }
        if ui
            .add_enabled(merged.is_ok(), egui::Button::new("确认合并到开场"))
            .clicked()
            && let Ok(after) = merged
        {
            *masks = after;
            self.editor.files.pending = None;
        } else if ui.button("取消载入方案").clicked()
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.editor.files.pending = None;
        }
    }
}

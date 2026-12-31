//! Final programme masks are separate from source-space masks. Never store
//! a frame in this editor. Only use a currently valid monitor texture.
pub(super) mod opening;
mod presets;
use super::{Duration, Edit, Instant, Status, Value, egui};
use orange_program::{
    canvas::Canvas,
    scene::{
        Rect, SCALE,
        capture::curtain::regions::{Change, LIMIT, Masks},
    },
};

pub(super) struct Context<'a> {
    pub session: &'a str,
    pub version: u64,
    pub gate: Option<u64>,
    pub enabled: bool,
    pub preview: Option<(Canvas, egui::TextureId)>,
}

struct Removal {
    layer: usize,
    rect: Rect,
    gate: u64,
    version: u64,
    revision: u64,
    since: Instant,
}

const TOP: Rect = Rect {
    x: 0,
    y: 0,
    w: 1000,
    h: 120,
};

pub(super) struct Panel {
    files: presets::Files,
    session: String,
    canvas: Canvas,
    draft: Rect,
    both: bool,
    removal: Option<Removal>,
    origin: Option<egui::Pos2>,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            files: Default::default(),
            session: String::new(),
            canvas: Canvas::Landscape,
            draft: TOP,
            both: false,
            removal: None,
            origin: None,
        }
    }
}

fn area(bounds: egui::Rect, r: Rect) -> egui::Rect {
    let unit = bounds.size() / f32::from(SCALE);
    egui::Rect::from_min_size(
        bounds.min + egui::vec2(f32::from(r.x), f32::from(r.y)) * unit,
        egui::vec2(f32::from(r.w), f32::from(r.h)) * unit,
    )
}

pub(super) fn selection(bounds: egui::Rect, start: egui::Pos2, end: egui::Pos2) -> Option<Rect> {
    if !bounds.is_positive() || !bounds.contains(start) || !end.is_finite() {
        return None;
    }
    let local =
        |pos: egui::Pos2| (bounds.clamp(pos) - bounds.min) / bounds.size() * f32::from(SCALE);
    let a = local(start);
    let b = local(end);
    let x = a.x.min(b.x).floor() as u16;
    let y = a.y.min(b.y).floor() as u16;
    let w = (a.x.max(b.x).ceil() as u16).min(SCALE).saturating_sub(x);
    let h = (a.y.max(b.y).ceil() as u16).min(SCALE).saturating_sub(y);
    (w >= 10 && h >= 10).then_some(Rect { x, y, w, h })
}

impl Panel {
    fn draw(
        &mut self,
        ui: &mut egui::Ui,
        texture: Option<egui::TextureId>,
        masks: &Masks,
        setup: bool,
    ) {
        let (w, h) = self.canvas.size();
        let scale = (ui.available_width().max(1.) / w as f32).min(290. / h as f32);
        let size = egui::vec2(w as f32, h as f32) * scale;
        let (bounds, response) = ui.allocate_exact_size(size, egui::Sense::drag());
        let p = ui.painter_at(bounds);
        if let Some(tex) = texture {
            p.image(
                tex,
                bounds,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                egui::Color32::WHITE,
            );
        } else {
            p.rect_filled(bounds, 0., egui::Color32::from_rgb(41, 52, 67));
        }
        let target = |pos: egui::Pos2| (pos - bounds.min) / bounds.size();
        if response.drag_started() && self.removal.is_none() {
            self.origin = ui
                .input(|i| i.pointer.press_origin())
                .filter(|p| bounds.contains(*p))
                .map(|p| target(p).to_pos2());
        }
        if let Some(start) = self.origin
            && let Some(at) = response.interact_pointer_pos()
            && let Some(r) = selection(bounds, bounds.min + start.to_vec2() * bounds.size(), at)
        {
            self.draft = r;
        }
        if !response.dragged() {
            self.origin = None;
        }
        for (i, &r) in masks.rows(self.canvas).iter().enumerate() {
            let frame = area(bounds, r);
            p.rect_filled(frame, 0., egui::Color32::BLACK);
            let colour = if self.removal.as_ref().is_some_and(|v| v.layer == i) {
                egui::Color32::LIGHT_RED
            } else {
                egui::Color32::WHITE
            };
            p.rect_stroke(frame, 0., (1., colour), egui::StrokeKind::Inside);
            p.text(
                frame.center(),
                egui::Align2::CENTER_CENTER,
                (i + 1).to_string(),
                egui::FontId::proportional(12.),
                colour,
            );
        }
        if self.removal.is_none() {
            let draft = area(bounds, self.draft);
            p.rect_filled(
                draft,
                0.,
                egui::Color32::from_rgba_unmultiplied(251, 155, 49, 58),
            );
            p.rect_stroke(
                draft,
                0.,
                (2., egui::Color32::from_rgb(255, 167, 66)),
                egui::StrokeKind::Inside,
            );
        }
        ui.weak(if setup && texture.is_some() {
            "草稿预览 · 拖动框选。橙框尚未加入，数字为开场遮挡。"
        } else if setup {
            "位置示意图 · 切换到相应画幅的场景草稿可查看画面。橙框尚未加入。"
        } else if texture.is_some() {
            "节目监看 · 拖动框选。橙框仅为草稿，数字为现有遮挡。"
        } else {
            "位置示意图 · 可拖动框选。切换到对应画幅的节目监看并关闭同步监听可查看画面。"
        });
    }

    fn fields(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for (name, rect) in [
                ("上沿", TOP),
                ("下沿", Rect { y: 880, ..TOP }),
                (
                    "左侧",
                    Rect {
                        w: 250,
                        ..Rect::FULL
                    },
                ),
                (
                    "右侧",
                    Rect {
                        x: 750,
                        w: 250,
                        ..Rect::FULL
                    },
                ),
                ("整幅", Rect::FULL),
            ] {
                if ui.button(name).clicked() {
                    self.draft = rect;
                }
            }
        });
        let bounds = &mut self.draft;
        ui.horizontal_wrapped(|ui| {
            ui.label("千分比");
            // Allow a full-frame source to shrink before moving it.
            ui.add(
                egui::DragValue::new(&mut bounds.w)
                    .range(10..=SCALE)
                    .prefix("宽 "),
            );
            ui.add(
                egui::DragValue::new(&mut bounds.h)
                    .range(10..=SCALE)
                    .prefix("高 "),
            );
            bounds.x = bounds.x.min(SCALE - bounds.w);
            bounds.y = bounds.y.min(SCALE - bounds.h);
            ui.add(
                egui::DragValue::new(&mut bounds.x)
                    .range(0..=SCALE - bounds.w)
                    .prefix("左 "),
            );
            ui.add(
                egui::DragValue::new(&mut bounds.y)
                    .range(0..=SCALE - bounds.h)
                    .prefix("上 "),
            );
        });
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        scene: &Value,
        status: Status,
        ctx: Context<'_>,
    ) -> Option<Edit> {
        let data = &scene["output_masks"];
        if data["version"] != 1 {
            *self = Self::default();
            return None;
        }
        let Ok(masks) = serde_json::from_value::<Masks>(data["masks"].clone()) else {
            return None;
        };
        let Ok(outputs) = serde_json::from_value::<Vec<Canvas>>(data["canvases"].clone()) else {
            return None;
        };
        if outputs.is_empty() || !masks.valid() {
            return None;
        }
        if self.session != ctx.session || !outputs.contains(&self.canvas) {
            *self = Self {
                canvas: outputs[0],
                session: ctx.session.to_owned(),
                ..Default::default()
            };
        }
        let enabled = ctx.enabled && scene["pending"] == false && !status.pending;
        let active = masks.rows(Canvas::Landscape).len();
        let tall = masks.rows(Canvas::Portrait).len();
        if active + tall > 0 {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("节目局部遮挡 · 横屏 {active} 处 · 竖屏 {tall} 处 · 切场后保持"),
            );
        }
        if self.removal.as_ref().is_some_and(|r| {
            !enabled
                || r.version != ctx.version
                || Some(r.gate) != ctx.gate
                || r.revision != status.revision
                || r.since.elapsed() >= Duration::from_secs(10)
                || masks.rows(self.canvas).get(r.layer) != Some(&r.rect)
                || ui.input(|i| i.key_pressed(egui::Key::Escape))
        }) {
            self.removal = None;
        }
        let mut command = None;
        let section=egui::CollapsingHeader::new("节目局部遮挡").id_salt(("output-masks",ctx.session)).show(ui,|ui|{
            ui.weak("只遮挡固定位置，包含净版录像。声音不变。切场后仍在原位，不跟随图层移动。备用画面不受影响。");
            let prior=self.canvas;
            ui.horizontal_wrapped(|ui|{
                for &side in &outputs{
                    let label=match side{Canvas::Landscape=>"横屏遮挡",Canvas::Portrait=>"竖屏遮挡"};
                    ui.selectable_value(&mut self.canvas,side,label);
                }
            });
            if prior!=self.canvas{self.removal=None;self.origin=None;self.draft=TOP;self.both=false;}
            let canvas=self.canvas;
            let texture=ctx.preview.filter(|(c,_)|*c==canvas && ctx.gate.is_some() && enabled).map(|(_,id)|id);
            self.draw(ui,texture,&masks,false);
            if !masks.is_empty() || self.files.busy(){
                self.files.show(ui,&masks,false,enabled);
            }
            let edit=|change|Edit::OutputMask{change,version:ctx.version,gate:ctx.gate,revision:status.revision,seen_ms:status.now_ms};
            if let Some(r)=&self.removal{
                ui.strong(format!("解除 {} 的第 {} 处遮挡会露出当前位置的内容。请先核对来源。",canvas.label(),r.layer+1));
                if ui.button("确认解除这一处").clicked(){
                    command=Some(edit(Change::Remove{canvas,rect:r.rect}));
                    self.removal=None;
                }
                if ui.button("取消解除").clicked(){self.removal=None;}
            }else{
                self.fields(ui);
                if outputs.len()==2 {ui.checkbox(&mut self.both,"同时遮挡另一画幅相同比例区域");}else{self.both=false;}
                let change=Change::Add{canvas,both:self.both,rect:self.draft};
                let label=if self.both{"两幅同时添加遮挡"}else{"添加节目遮挡"};
                if ui.add_enabled(enabled&&masks.accepts(change)&&self.origin.is_none(),egui::Button::new(label)).clicked(){
                    command=Some(edit(change));
                }
                ui.weak(format!("每幅最多 {LIMIT} 处，不可重复。请等待生效并查看监看后再展示敏感内容。"));
                for (i,r) in masks.rows(canvas).iter().enumerate(){
                    ui.horizontal_wrapped(|ui|{
                        ui.label(format!("#{} · 左 {} 上 {} 宽 {} 高 {}",i+1,r.x,r.y,r.w,r.h));
                        if ui.add_enabled(enabled&&ctx.gate.is_some(),egui::Button::new(format!("解除第 {} 处…",i+1))).clicked() && let Some(gate)=ctx.gate{
                            self.removal=Some(Removal{layer:i,rect:*r,gate,version:ctx.version,revision:status.revision,since:Instant::now()});
                        }
                    });
                }
            }
        });
        if section.body_returned.is_none() {
            self.removal = None;
            self.origin = None;
        }
        command
    }
}

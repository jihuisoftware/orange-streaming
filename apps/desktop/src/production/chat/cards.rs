//! Manual notes and moderated comments use the same two-step operator
//! workflow. The worker receives only the approved card, never a row handle,
//! author, provider message ID or draft.
pub(crate) mod deck;
pub(super) mod keywords;
mod narration;
pub(crate) mod poll;
mod ticker;
use super::{RowId, Source, connection, now};
use crate::production::nonce;
#[cfg(test)]
use crate::production::worker::Run;
use eframe::egui;
use orange_program::scene::{card::ticker::Ticker, ticker::Direction};
use orange_program::{
    canvas::Canvas,
    scene::card::{Accent, Graphic, Origin, Position, QUESTION, Spec, TEXT_LIMIT, TITLE_LIMIT},
    video::Resolution,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;
#[cfg(all(test, windows))]
pub(crate) use tests::output::card_pixels;

type Sources = BTreeMap<usize, Source>;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy)]
struct Pin {
    row: RowId,
    link: i64,
}
impl Pin {
    fn origin(self) -> Origin {
        Origin {
            target: self.row.target as u8,
            connection: self.link,
        }
    }
    fn present(self, sources: &Sources, s: &Value) -> bool {
        connection(s, self.row.target) == Some(self.link)
            && sources
                .get(&self.row.target)
                .is_some_and(|src| src.connected() && src.inbox.available(self.row.serial, now()))
    }
}

#[derive(PartialEq, Eq, Clone)]
struct Stamp {
    session: String,
    version: u64,
    gate: u64,
    scene: u64,
    resolution: Resolution,
}
impl Stamp {
    fn read(s: &Value) -> Option<Self> {
        if s["source"] != "publishing"
            || s["mode"] != "scene"
            || s["standby"]["active"] != false
            || s["standby"]["pending"] != false
            || s["scene"]["pending"] != false
        {
            return None;
        }
        Some(Self {
            session: s["session_id"].as_str()?.to_owned(),
            version: s["card"]["revision"].as_u64()?,
            gate: s["standby"]["revision"].as_u64()?,
            scene: s["scene"]["version"].as_u64()?,
            resolution: serde_json::from_value(s["programme"]["profile"]["resolution"].clone())
                .ok()?,
        })
    }
}
struct Preview {
    stamp: Stamp,
    spec: Spec,
    read_aloud: bool,
    motion: Option<Box<ticker::Motion>>,
    textures: [(egui::TextureHandle, egui::Rect); 2],
}
impl Preview {
    fn prepare(ctx: &egui::Context, stamp: Stamp, spec: &Spec) -> Result<Self> {
        Self::build(ctx, stamp, spec, spec.scroll)
    }
    fn build(
        ctx: &egui::Context,
        stamp: Stamp,
        spec: &Spec,
        direction: Option<Direction>,
    ) -> Result<Self> {
        let build = |canvas| match direction {
            Some(dir) => Graphic::build_ticker(spec, dir, canvas, stamp.resolution),
            None => Graphic::build(spec, canvas, stamp.resolution),
        };
        let graphics = [build(Canvas::Landscape)?, build(Canvas::Portrait)?];
        let texture = |canvas: Canvas, card: &Graphic| -> (egui::TextureHandle, egui::Rect) {
            let (w, h) = stamp.resolution.size(canvas);
            let width = card.image.width();
            let height = card.image.height();
            let data = egui::ColorImage::from_rgba_unmultiplied(
                [width as usize, height as usize],
                card.image.as_raw(),
            );
            let handle = ctx.load_texture("card-rehearsal", data, egui::TextureOptions::LINEAR);
            let bounds = egui::Rect::from_min_max(
                egui::pos2(card.x as f32 / w as f32, card.y as f32 / h as f32),
                egui::pos2(
                    (card.x + width) as f32 / w as f32,
                    (card.y + height) as f32 / h as f32,
                ),
            );
            (handle, bounds)
        };
        let textures = [
            texture(Canvas::Landscape, &graphics[0]),
            texture(Canvas::Portrait, &graphics[1]),
        ];
        let motion = direction.map(|d| Box::new(ticker::Motion::new(d, graphics, spec.seconds)));
        Ok(Self {
            stamp,
            spec: spec.clone(),
            read_aloud: false,
            motion,
            textures,
        })
    }
    fn draw_animated(&mut self, ui: &mut egui::Ui) {
        if let Some(motion) = &mut self.motion {
            motion.update(ui, &mut self.textures, self.stamp.resolution);
        }
        self.draw(ui);
    }
    fn draw(&self, ui: &mut egui::Ui) {
        let area = (ui.available_width() - ui.spacing().item_spacing.x).clamp(1., 720.);
        let h = area / (16. / 9. + 9. / 16.);
        ui.horizontal(|ui| {
            for ((texture, placement), ratio) in self.textures.iter().zip([16. / 9., 9. / 16.]) {
                let (bounds, _) =
                    ui.allocate_exact_size(egui::vec2(h * ratio, h), egui::Sense::hover());
                ui.painter()
                    .rect_filled(bounds, 5., egui::Color32::from_rgb(51, 61, 79));
                let at = |p: egui::Pos2| bounds.min + bounds.size() * p.to_vec2();
                let unit = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
                ui.painter().image(
                    texture.id(),
                    egui::Rect::from_min_max(at(placement.min), at(placement.max)),
                    unit,
                    egui::Color32::WHITE,
                );
            }
        });
        ui.label("示意背景 · 信息卡会出现在所有节目画幅、普通录像和推流中，包括稍后启用的目标。净版录像不显示信息卡。");
    }
}

struct Draft {
    spec: Spec,
    direction: Option<Direction>,
    pin: Option<Pin>,
    // Operator reference only. Never include the original question in
    // the public spec, rendered textures, worker request or history.
    reply_to: Option<String>,
    preview: Option<Preview>,
    note: String,
}
impl Draft {
    fn new(spec: Spec, pin: Option<Pin>) -> Self {
        Self {
            spec,
            pin,
            reply_to: None,
            direction: None,
            preview: None,
            note: String::new(),
        }
    }
    fn review(&mut self, ctx: &egui::Context, s: &Value) -> Result<()> {
        let stamp = Stamp::read(s).ok_or("请等待场景切换完成并退出备用")?;
        self.spec.text = self.spec.text.trim().to_owned();
        self.spec.title = self.spec.title.trim().to_owned();
        if self.reply_to.is_some() {
            if s["card"]["reply_version"] != 1 {
                return Err("当前媒体进程不支持回复上屏");
            }
            self.spec.validate_reply(self.pin.map(Pin::origin))?;
        } else {
            self.spec.validate(self.pin.map(Pin::origin))?;
        }
        if self.direction.is_some() && s["card"]["ticker_version"] != 1 {
            return Err("当前媒体进程不支持滚动字幕条");
        }
        self.preview = Some(Preview::build(ctx, stamp, &self.spec, self.direction)?);
        Ok(())
    }
    fn command(&self, sources: &Sources, s: &Value, id: &str) -> Result<Value> {
        let review = self.preview.as_ref().ok_or("请先预览信息卡")?;
        if Stamp::read(s).as_ref() != Some(&review.stamp) || review.spec != self.spec {
            return Err("场景或信息卡已变化，请重新预览");
        }
        if self.pin.is_some_and(|p| !p.present(sources, s)) {
            return Err("评论来源已变化");
        }
        let mut spec = if self.reply_to.is_some() {
            if s["card"]["reply_version"] != 1 {
                return Err("回复上屏已不可用");
            }
            review.spec.validate_reply(self.pin.map(Pin::origin))?;
            json!({"reply": review.spec})
        } else {
            json!(review.spec)
        };
        if self.direction != review.motion.as_ref().map(|m| m.direction) {
            return Err("滚动方向已变化，请重新预览");
        }
        if let Some(direction) = self.direction {
            if s["card"]["ticker_version"] != 1 {
                return Err("滚动字幕条已不可用");
            }
            let ticker = Ticker {
                spec: review.spec.clone(),
                direction,
                reply: self.reply_to.is_some(),
            };
            ticker.validate(self.pin.map(Pin::origin))?;
            spec = json!({"ticker":ticker});
        }
        let issued = s["card"]["now_ms"].as_u64().ok_or("请等待本场信息刷新")?;
        let mut cmd = json!({"command":"show_card","edit":{"id":id,"scene":review.stamp.scene,"gate":review.stamp.gate,
            "expected":review.stamp.version,"issued_ms":issued,"origin":self.pin.map(Pin::origin),"spec":spec}});
        if review.read_aloud {
            if self.pin.is_some() || self.reply_to.is_some() || review.spec.seconds == 0 {
                return Err("只可朗读定时公告正文");
            }
            narration::attach(&mut cmd, s, &[true])?;
        }
        Ok(cmd)
    }
    // Copy only the two fields visible to the editor. Never include private
    // aliases, product codes, script notes or the unedited catalogue record.
    fn material(&mut self, item: &orange_program::materials::Card) -> bool {
        if !item.approved || (self.pin.is_some() && self.reply_to.is_none()) {
            return false;
        }
        if self.reply_to.is_none() {
            self.spec.title = item.title.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        self.spec.text = item.facts.split_whitespace().collect::<Vec<_>>().join(" ");
        self.preview = None;
        self.note.clear();
        true
    }
    fn edit(
        &mut self,
        ui: &mut egui::Ui,
        materials: &[orange_program::materials::Card],
        timed: bool,
    ) {
        if (self.pin.is_none() || self.reply_to.is_some())
            && materials.iter().any(|item| item.approved)
        {
            egui::ComboBox::from_id_salt("approved-card-material")
                .selected_text("从已审核商品或知识填入…")
                .show_ui(ui, |ui| {
                    for item in materials.iter().filter(|c| c.approved) {
                        if ui
                            .selectable_label(
                                false,
                                format!("{} · {} · {}", item.kind.label(), item.code, item.title),
                            )
                            .clicked()
                        {
                            self.material(item);
                        }
                    }
                });
        }
        if let Some(pin) = self.pin {
            if self.reply_to.is_some() {
                ui.weak("仅在节目中显示答复，不向聊天室发消息，也不会触发语音。");
            } else if pin.row.target == 0 {
                ui.strong("模拟提问 · 仅本机录像");
            } else {
                ui.strong(format!(
                    "目标 {} · 连接 #{} · 观众提问",
                    pin.row.target, pin.link
                ));
            }
            ui.weak("只上屏核对后的正文，昵称不会自动加入。请删除隐私、链接或不适合直播的内容。");
        } else {
            ui.horizontal_wrapped(|ui| {
                for label in ["公告", "商品推荐", "嘉宾介绍"] {
                    if ui.button(label).clicked() {
                        self.spec.title = label.to_owned();
                    }
                }
                ui.add(egui::TextEdit::singleline(&mut self.spec.title).hint_text("标题（可选）"));
            });
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.spec.text)
                .hint_text(if self.reply_to.is_some() {
                    "填写给观众的回复"
                } else {
                    "输入要展示的文字"
                })
                .desired_width(f32::INFINITY),
        );
        let n = self.spec.text.chars().count();
        let title = self.spec.title.chars().count();
        let layout = if self.direction.is_some() {
            "单行滚动一次"
        } else {
            "自动换行"
        };
        let counts = format!("标题 {title}/{TITLE_LIMIT} 字 · 正文 {n}/{TEXT_LIMIT} 字 · {layout}");
        if title > TITLE_LIMIT || n > TEXT_LIMIT {
            ui.colored_label(ui.visuals().warn_fg_color, format!("{counts} · 请精简"));
        } else {
            ui.weak(counts);
        }
        ui.horizontal_wrapped(|ui| {
            for (accent, label) in Accent::ALL
                .into_iter()
                .zip(["橙色", "青绿", "蓝色", "玫红"])
            {
                let [r, g, b] = accent.rgb();
                ui.selectable_value(
                    &mut self.spec.accent,
                    accent,
                    egui::RichText::new(label).color(egui::Color32::from_rgb(r, g, b)),
                );
            }
            ui.separator();
            ui.selectable_value(&mut self.spec.position, Position::Upper, "上方");
            ui.selectable_value(&mut self.spec.position, Position::Lower, "下方");
        });
        ui.horizontal_wrapped(|ui| {
            if self.pin.is_none() && !timed && self.direction.is_none() {
                let mut hold = self.spec.seconds == 0;
                if ui.checkbox(&mut hold, "保持到手动撤下").changed() {
                    self.spec.seconds = if hold { 0 } else { 10 };
                }
            }
            if self.spec.seconds > 0 {
                let max = if self.pin.is_some() { 30 } else { 120 };
                ui.label("显示");
                ui.add(
                    egui::DragValue::new(&mut self.spec.seconds)
                        .range(3..=max)
                        .suffix(" 秒"),
                );
            }
        });
    }
}

struct Lease {
    pin: Pin,
    id: String,
    submitted: Instant,
    seen: bool,
    last_ping: Option<Instant>,
}

impl Lease {
    fn maintain(
        &mut self,
        sources: &mut Sources,
        s: &Value,
        send: &mut impl FnMut(Value) -> bool,
    ) -> bool {
        let card = &s["card"];
        let visible = card["id"].as_str() == Some(self.id.as_str());
        if !visible && (self.seen || self.submitted.elapsed() >= Duration::from_secs(4)) {
            return false;
        }
        self.seen |= visible;
        if !self.pin.present(sources, s) {
            // A hide queued behind an in-flight show still addresses just
            // this card. The worker also expires the lease without us.
            return !send(json!({"command":"hide_card","id":self.id}));
        }
        if visible
            && card["reply"] == true
            && card["start_sample_48k"].is_u64()
            && card["origin"]["target"].as_u64() == Some(self.pin.row.target as u64)
            && card["origin"]["connection"].as_i64() == Some(self.pin.link)
            && let Some(row) = sources.get_mut(&self.pin.row.target).and_then(|src| {
                src.inbox
                    .pending
                    .iter_mut()
                    .find(|r| r.serial == self.pin.row.serial)
            })
        {
            row.screen_reply = true;
        }
        if visible
            && self
                .last_ping
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(650))
            && let Some(at) = card["now_ms"].as_u64()
            && send(json!({"command":"renew_card","id":self.id,"issued_ms":at}))
        {
            self.last_ping = Some(Instant::now());
        }
        true
    }
}

#[derive(Default)]
pub(super) struct Panel {
    draft: Option<Draft>,
    leases: Vec<Lease>,
    message: String,
    pending: Option<(String, Instant)>,
}
impl Panel {
    pub fn editing(&self) -> bool {
        self.draft.is_some()
    }
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some() || self.editing()
    }
    pub fn can_draft(&self, s: &Value) -> bool {
        self.draft.is_none() && self.pending.is_none() && Stamp::read(s).is_some()
    }
    pub fn select(&mut self, sources: &Sources, s: &Value, id: RowId) -> Result<()> {
        self.comment(sources, s, id, false)
    }
    pub fn reply(&mut self, sources: &Sources, s: &Value, id: RowId) -> Result<()> {
        if s["card"]["reply_version"] != 1 {
            return Err("当前媒体进程不支持回复上屏");
        }
        self.comment(sources, s, id, true)
    }
    fn comment(&mut self, sources: &Sources, s: &Value, id: RowId, reply: bool) -> Result<()> {
        if !self.can_draft(s) {
            return Err("请先完成当前信息卡编辑并等待节目就绪");
        }
        let pin = Pin {
            row: id,
            link: connection(s, id.target).ok_or("推流连接未就绪")?,
        };
        if !pin.present(sources, s) {
            return Err("评论已撤回或来源已断开");
        }
        let row = sources[&id.target]
            .inbox
            .pending
            .iter()
            .find(|v| v.serial == id.serial)
            .ok_or("评论已移除")?;
        let question = row.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut draft = Draft::new(Spec::default(), Some(pin));
        if reply {
            draft.reply_to = Some(question);
            draft.spec.title = pin.origin().reply_title().into();
            draft.spec.accent = Accent::Jade;
        } else {
            draft.spec.title = if id.target == 0 {
                orange_program::scene::card::PRACTICE_QUESTION
            } else {
                QUESTION
            }
            .into();
            draft.spec.text = question;
        }
        self.draft = Some(draft);
        self.message.clear();
        Ok(())
    }
    pub fn release(&mut self) {
        *self = Self::default();
    }
    pub fn tick(&mut self, sources: &mut Sources, s: &Value, mut send: impl FnMut(Value) -> bool) {
        if self
            .draft
            .as_ref()
            .and_then(|d| d.pin)
            .is_some_and(|p| !p.present(sources, s))
        {
            self.draft = None;
            self.message = "评论已失效，已丢弃待上屏内容。".into();
        }
        if let Some(d) = &mut self.draft
            && d.preview
                .as_ref()
                .is_some_and(|r| Some(&r.stamp) != Stamp::read(s).as_ref())
        {
            d.preview = None;
            d.note = "场景或信息卡状态已变化，请重新预览。".into();
        }
        let card = &s["card"];
        if let Some((token, submitted)) = &self.pending {
            if card["id"].as_str() == Some(token.as_str()) {
                self.pending = None;
                self.message.clear();
            } else if submitted.elapsed() >= Duration::from_secs(4) {
                self.pending = None;
                self.message = "未确认上屏，请核对监看和场次状态。".into();
            }
        }
        self.leases
            .retain_mut(|lease| lease.maintain(sources, s, &mut send));
    }
    fn submit(
        &mut self,
        sources: &Sources,
        s: &Value,
        send: impl FnOnce(Value) -> bool,
    ) -> Result<()> {
        let draft = self.draft.as_ref().ok_or("请先填写信息卡")?;
        let id = nonce()?;
        let cmd = draft.command(sources, s, &id)?;
        if !send(cmd) {
            return Err("控制请求繁忙，请稍后重试");
        }
        self.pending = Some((id.clone(), Instant::now()));
        if let Some(pin) = draft.pin {
            self.leases.push(Lease {
                pin,
                id,
                submitted: Instant::now(),
                seen: false,
                last_ping: None,
            });
        }
        self.draft = None;
        self.message = "已提交信息卡，请核对节目监看。".into();
        Ok(())
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        sources: &Sources,
        s: &Value,
        send: &mut impl FnMut(Value) -> bool,
        materials: &[orange_program::materials::Card],
    ) {
        let card = &s["card"];
        if !card["revision"].is_u64() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong("直播信息卡");
            if ui
                .add_enabled(self.can_draft(s), egui::Button::new("编辑上屏文字…"))
                .clicked()
            {
                self.draft = Some(Draft::new(Spec::default(), None));
                self.message.clear();
            }
            if let Some(id) = card["id"].as_str() {
                let kind = if card["poll"]["counts"].is_array() {
                    "投票结果"
                } else if card["poll"].is_object() {
                    "投票中"
                } else if card["rotation"].is_object() {
                    "卡组"
                } else if card["keyword_reply"] == true {
                    if card["origin"]["target"] == 0 {
                        "模拟关键词回应"
                    } else {
                        "关键词回应"
                    }
                } else if card["reply"] == true {
                    if card["origin"]["target"] == 0 {
                        "模拟回复"
                    } else {
                        "主播回复"
                    }
                } else if card["origin"]["target"] == 0 {
                    "模拟提问"
                } else if card["origin"].is_object() {
                    "观众提问"
                } else {
                    "手动信息"
                };
                let state = if card["start_sample_48k"].is_null() {
                    "准备中".into()
                } else if let Some(ms) = card["remaining_ms"].as_u64() {
                    format!("剩余 {} 秒", ms.div_ceil(1000))
                } else {
                    "保持显示".into()
                };
                let motion = match card["ticker"].as_str() {
                    Some("left") => " · 向左滚动",
                    Some("right") => " · 向右滚动",
                    _ => "",
                };
                let voice = if card["read_aloud"] == true {
                    " · 已授权朗读"
                } else {
                    ""
                };
                ui.label(format!("{kind}{motion}{voice} · {state}"));
                if ui.button("立即撤下").clicked() && !send(json!({"command":"hide_card","id":id}))
                {
                    self.message = "控制通路忙，请再次撤下并核对监看。".into();
                }
            }
        });
        if let Some(label) = match card["last"].as_str() {
            Some("source_lost") => Some("评论推流连接已变化，已撤下"),
            Some("controller_lost") => Some("未收到中控续期，信息卡已撤下"),
            Some("scene_changed") => Some("切场期间信息卡未生效，请重新核对"),
            Some("covered") => Some("进入备用时已撤下信息卡"),
            Some("expired") => Some("信息卡已到时"),
            Some("complete") => Some("卡组播放完毕，节目继续"),
            Some("hidden") => Some("信息卡已撤下"),
            _ => None,
        } {
            ui.weak(label);
        }
        if !self.message.is_empty() {
            ui.weak(&self.message);
        }
        let Some(d) = &mut self.draft else { return };
        let mut open = true;
        let mut confirm = false;
        egui::Window::new("信息卡预览与确认")
            .id(egui::Id::new("studio-live-card"))
            .open(&mut open)
            .default_width(560.)
            .vscroll(true)
            .show(ui.ctx(), |ui| {
                if let Some(question) = &d.reply_to
                    && let Some(pin) = d.pin
                {
                    ui.strong(if pin.row.target == 0 {
                        "模拟回复 · 仅本机录像".to_owned()
                    } else {
                        format!("主播回复 · 来自目标 {} · 所有节目画幅可见", pin.row.target)
                    });
                    ui.group(|ui| {
                        ui.weak("原问题 · 仅供核对，不随回复上屏");
                        ui.label(question);
                    });
                }
                if let Some(preview) = &mut d.preview {
                    preview.draw_animated(ui);
                    ui.label(format!("{}  {}", d.spec.title, d.spec.text));
                    let duration = if d.spec.seconds == 0 {
                        "保持到手动撤下".to_string()
                    } else {
                        format!("显示 {} 秒", d.spec.seconds)
                    };
                    ui.weak(duration);
                    if d.pin.is_none() && d.spec.seconds != 0 {
                        narration::choose(ui, s, &mut preview.read_aloud);
                    }
                    if ui.button("返回修改").clicked() {
                        d.preview = None;
                    } else if ui
                        .button(if preview.read_aloud {
                            if card["id"].is_string() {
                                "确认替换并朗读"
                            } else {
                                "确认上屏并朗读"
                            }
                        } else if d.reply_to.is_some() {
                            if card["id"].is_string() {
                                "确认用回复替换当前信息卡"
                            } else {
                                "确认回复上屏"
                            }
                        } else if card["id"].is_string() {
                            "确认替换当前信息卡"
                        } else {
                            "确认上屏"
                        })
                        .clicked()
                    {
                        confirm = true;
                    }
                } else {
                    if card["ticker_version"] == 1 {
                        ticker::controls(ui, d);
                    } else {
                        d.direction = None;
                    }
                    d.edit(ui, materials, false);
                    if ui.button("预览横竖屏").clicked() {
                        d.note = d.review(ui.ctx(), s).err().unwrap_or_default().to_string();
                    }
                }
                if !d.note.is_empty() {
                    ui.colored_label(ui.visuals().warn_fg_color, &d.note);
                }
            });
        if !open {
            self.draft = None;
        } else if confirm && let Err(msg) = self.submit(sources, s, send) {
            self.message = msg.into();
        }
    }
}

//! The room's manual card list lives outside the transient moderation desk.
//! Never infer a publish request from an import, a room change or a preview.
pub(crate) mod storage;
#[cfg(test)]
mod tests;

#[cfg(all(test, windows))]
pub(crate) use tests::output::voice_peaks;

use super::{Draft, Preview, Stamp, nonce};
use crate::production::worker::Run;
use eframe::egui;
use orange_program::{
    materials::Card,
    scene::card::{
        Spec,
        deck::{Deck, Edit, MAX_CARDS, MAX_GAP, MAX_ROUNDS},
    },
    video::Resolution,
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Inspect,
    Single,
    Rotation,
}

/// Route the reviewed payload through the desk which owns this session.
pub(crate) enum Output<'a> {
    Studio(Option<&'a Run>),
    #[cfg(windows)]
    Room {
        store: &'a crate::room::RoomStore,
        send: &'a mut dyn FnMut(Value) -> bool,
    },
}
impl Output<'_> {
    fn send(&mut self, command: Value) -> bool {
        match self {
            Self::Studio(run) => run.is_some_and(|r| r.try_command(command)),
            #[cfg(windows)]
            Self::Room { send, .. } => send(command),
        }
    }
}

struct Review {
    frozen: Deck,
    mode: Mode,
    index: usize,
    spoken: Vec<bool>,
    visited: Vec<bool>,
    image: Preview,
}
impl Review {
    fn supported(deck: &Deck, index: usize, mode: Mode, s: &Value) -> bool {
        s["card"]["deck_version"] == 1
            && (s["card"]["deck_tickers"] == true
                || match mode {
                    Mode::Rotation => deck.cards.iter().all(|c| c.scroll.is_none()),
                    Mode::Single => deck.cards.get(index).is_some_and(|c| c.scroll.is_none()),
                    Mode::Inspect => true,
                })
    }
    fn new(
        ctx: &egui::Context,
        deck: &Deck,
        selected: usize,
        resolution: Resolution,
        mode: Mode,
        live: Option<&Value>,
    ) -> Result<Self> {
        let stamp = if mode == Mode::Inspect {
            Stamp {
                session: String::new(),
                scene: 0,
                gate: 0,
                version: 0,
                resolution,
            }
        } else {
            let state = live.ok_or("请先开始本场录制或推流")?;
            if !Self::supported(deck, selected, mode, state) {
                return Err("请使用新版媒体进程");
            }
            Stamp::read(state).ok_or("请等待场景就绪并退出备用")?
        };
        if mode == Mode::Rotation {
            deck.validate()?;
        }
        let index = if mode == Mode::Rotation { 0 } else { selected };
        let spec = deck.cards.get(index).ok_or("请先选择一张卡")?;
        let image = Preview::prepare(ctx, stamp, spec)?;
        let mut visited = vec![false; deck.cards.len()];
        visited[index] = true;
        Ok(Self {
            frozen: deck.clone(),
            mode,
            index,
            spoken: vec![false; deck.cards.len()],
            visited,
            image,
        })
    }

    fn page(&mut self, ctx: &egui::Context, index: usize) -> Result<()> {
        let spec = self.frozen.cards.get(index).ok_or("找不到这张卡")?;
        self.image = Preview::prepare(ctx, self.image.stamp.clone(), spec)?;
        self.index = index;
        self.visited[index] = true;
        Ok(())
    }

    fn current(&self, deck: &Deck, live: Option<&Value>, resolution: Resolution) -> bool {
        self.frozen == *deck
            && if self.mode == Mode::Inspect {
                resolution == self.image.stamp.resolution
            } else {
                live.is_some_and(|s| {
                    Self::supported(deck, self.index, self.mode, s)
                        && Stamp::read(s).as_ref() == Some(&self.image.stamp)
                })
            }
    }

    fn ready(&self) -> bool {
        self.mode == Mode::Single || self.mode == Mode::Rotation && self.visited.iter().all(|b| *b)
    }
    fn command(&self, deck: &Deck, s: &Value, id: &str) -> Result<Value> {
        let stamp = &self.image.stamp;
        if !self.ready() || !self.current(deck, Some(s), stamp.resolution) {
            return Err("请重新核对当前场次和全部待播信息卡");
        }
        let content = if self.mode == Mode::Rotation {
            json!(self.frozen)
        } else {
            json!(self.image.spec)
        };
        let issued = s["card"]["now_ms"].as_u64().ok_or("请等待本场刷新")?;
        let mut cmd = json!({"command":"show_card","edit":{"id":id,"scene":stamp.scene,"gate":stamp.gate,
            "expected":stamp.version,"issued_ms":issued,"origin":null,"spec":content}});
        let selected = if self.mode == Mode::Rotation {
            &self.spoken[..]
        } else {
            std::slice::from_ref(&self.spoken[self.index])
        };
        super::narration::attach(&mut cmd, s, selected)?;
        Ok(cmd)
    }
}

/// Review a single saved card without changing the editable deck or selection.
pub(super) struct Single(Review);

impl Single {
    pub(super) fn new(ctx: &egui::Context, s: &Value, spec: &Spec) -> Result<Self> {
        let resolution = Stamp::read(s).ok_or("请等待场景就绪")?.resolution;
        let deck = Deck {
            cards: vec![spec.clone()],
            ..Default::default()
        };
        deck.validate()?;
        Review::new(ctx, &deck, 0, resolution, Mode::Single, Some(s)).map(Self)
    }
    pub(super) fn current(&self, s: &Value, spec: &Spec) -> bool {
        self.0.image.spec == *spec
            && self
                .0
                .current(&self.0.frozen, Some(s), self.0.image.stamp.resolution)
    }
    pub(super) fn draw(&mut self, ui: &mut egui::Ui, s: &Value) -> bool {
        let review = &mut self.0;
        let spec = &review.image.spec;
        ui.label(format!(
            "{}  {} · {} 秒{}",
            spec.title,
            spec.text,
            spec.seconds,
            spec.motion_label()
        ));
        review.image.draw_animated(ui);
        super::narration::choose(ui, s, &mut review.spoken[0]);
        review.spoken[0]
    }
    pub(super) fn command(&self, s: &Value, id: &str) -> Result<Value> {
        self.0.command(&self.0.frozen, s, id)
    }
}

#[derive(Default)]
pub(crate) struct Panel {
    room: Option<storage::Room>,
    deck: Deck,
    selected: usize,
    importing: Option<Deck>,
    review: Option<Review>,
    clearing: bool,
    pending: Option<(String, Instant)>,
    note: String,
}

fn summary(d: &Deck) -> String {
    let length = match d.total_seconds() {
        Some(s) => format!(
            "{} 轮 · {:02}:{:02}:{:02}",
            d.rounds,
            s / 3600,
            s / 60 % 60,
            s % 60
        ),
        None => "持续循环".to_owned(),
    };
    format!(
        "{} 张 · 间隔 {} 秒 · {length}",
        d.cards.len(),
        d.gap_seconds
    )
}

fn title(spec: &Spec) -> String {
    let value = if spec.title.trim().is_empty() {
        spec.text.trim()
    } else {
        spec.title.trim()
    };
    if value.is_empty() {
        return "待填写".into();
    }
    let mut chars = value.chars();
    let mut title = chars.by_ref().take(20).collect::<String>();
    if chars.next().is_some() {
        title.push('…');
    }
    title
}

impl Panel {
    fn reset(&mut self, deck: Deck) {
        self.deck = deck;
        self.selected = 0;
        self.review = None;
        self.clearing = false;
        self.importing = None;
    }
    #[cfg(windows)]
    pub(crate) fn discard_edits(&mut self) {
        self.revert();
        self.note.clear();
    }
    pub(crate) fn cancel_review(&mut self) {
        self.review = None;
    }
    pub(crate) fn reviewing(&self) -> bool {
        self.review.is_some()
    }

    fn controls(&mut self, ui: &mut egui::Ui, s: &Value, output: &mut Output<'_>) {
        let card = &s["card"];
        let r = &card["rotation"];
        let (Some(id), Some(revision), Some(index), Some(total), Some(round), Some(rounds)) = (
            card["id"].as_str(),
            r["revision"].as_u64(),
            r["index"].as_u64(),
            r["total"].as_u64(),
            r["round"].as_u64(),
            r["rounds"].as_u64(),
        ) else {
            return;
        };
        let paused = r["paused"] == true;
        let state = if paused {
            "已暂停"
        } else if r["gap"] == true {
            "空档"
        } else {
            "显示中"
        };
        let rounds = if rounds == 0 {
            "循环".into()
        } else {
            rounds.to_string()
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "信息卡轮播 · 第 {round}/{rounds} 轮 · 第 {index}/{total} 张 · {state}"
            ));

            let enabled = r["pending"] == false && card["start_sample_48k"].is_u64();
            let mut send = |op: Edit| {
                if !output.send(
                    json!({"command":"edit_card_deck","id":id,"expected":revision,"operation":op}),
                ) {
                    self.note = "控制请求繁忙，请核对轮播状态后重试。".into();
                }
            };
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(if paused {
                        "继续信息卡"
                    } else {
                        "暂停信息卡"
                    }),
                )
                .clicked()
            {
                send(if paused { Edit::Resume } else { Edit::Pause });
            }
            if ui
                .add_enabled(enabled && !paused, egui::Button::new("提前切到下一张"))
                .clicked()
            {
                send(Edit::Next);
            }
        });
    }

    fn entries(&mut self, ui: &mut egui::Ui, materials: &[Card]) {
        let count = self.deck.cards.len();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(count < MAX_CARDS, egui::Button::new("添加信息卡"))
                .clicked()
            {
                self.deck.cards.push(Spec::default());
                self.selected = count;
            }
            if ui
                .add_enabled(
                    count > 0 && count < MAX_CARDS,
                    egui::Button::new("复制选中卡"),
                )
                .clicked()
            {
                let item = self.deck.cards[self.selected].clone();
                self.selected += 1;
                self.deck.cards.insert(self.selected, item);
            }
        });
        if self.deck.cards.is_empty() {
            ui.weak("可先准备公告、商品和知识卡。观众评论不进入本列表。");
            return;
        }
        egui::ScrollArea::vertical()
            .max_height(155.)
            .id_salt("card-deck-rows")
            .show(ui, |ui| {
                for (i, card) in self.deck.cards.iter().enumerate() {
                    let text = format!(
                        "{}. {} · {} 秒{}",
                        i + 1,
                        title(card),
                        card.seconds,
                        card.motion_label()
                    );
                    let row = ui.selectable_value(&mut self.selected, i, text);
                    if self.selected == i && count != self.deck.cards.len() {
                        row.scroll_to_me(None);
                    }
                }
            });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(self.selected > 0, egui::Button::new("上移卡片"))
                .clicked()
            {
                self.deck.cards.swap(self.selected, self.selected - 1);
                self.selected -= 1;
            }
            if ui
                .add_enabled(
                    self.selected + 1 < self.deck.cards.len(),
                    egui::Button::new("下移卡片"),
                )
                .clicked()
            {
                self.deck.cards.swap(self.selected, self.selected + 1);
                self.selected += 1;
            }
            if ui.button("移除选中卡").clicked() {
                self.deck.cards.remove(self.selected);
                self.selected = self.selected.min(self.deck.cards.len().saturating_sub(1));
            }
        });
        let Some(card) = self.deck.cards.get_mut(self.selected) else {
            return;
        };
        ui.push_id(("card-editor", self.selected), |ui| {
            let mut draft = Draft::new(card.clone(), None);
            draft.direction = card.scroll;
            super::ticker::controls(ui, &mut draft);
            draft.edit(ui, materials, true);
            draft.spec.scroll = draft.direction;
            *card = draft.spec;
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("卡片间隔");
            ui.add(
                egui::DragValue::new(&mut self.deck.gap_seconds)
                    .range(0..=MAX_GAP)
                    .suffix(" 秒"),
            );
            let mut continuous = self.deck.rounds == 0;
            if ui.checkbox(&mut continuous, "循环信息卡").changed() {
                self.deck.rounds = if continuous { 0 } else { 1 };
            }
            if !continuous {
                ui.add(
                    egui::DragValue::new(&mut self.deck.rounds)
                        .range(1..=MAX_ROUNDS)
                        .suffix(" 轮"),
                );
            }
        });
        ui.weak(summary(&self.deck));
        if let Some((index, reason)) = self
            .deck
            .cards
            .iter()
            .enumerate()
            .find_map(|(i, c)| c.validate(None).err().map(|e| (i, e)))
        {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("第 {} 张 · {reason}", index + 1),
            );
        }
    }
    fn files(&mut self, ui: &mut egui::Ui, output: &Output<'_>) {
        let dialog = || rfd::FileDialog::new().add_filter("信息卡列表", &["orange-cards"]);
        if let Some(room) = &self.room
            && let Err(reason) = room.saved
        {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{reason}，原有内容已保留。"),
            );
        }
        let valid = self.deck.validate().is_ok();
        let dirty = self.dirty();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.room.is_some() && valid && dirty,
                    egui::Button::new("保存本房间卡组"),
                )
                .clicked()
            {
                self.note = self
                    .save(output)
                    .err()
                    .unwrap_or("已保存。下场仍须确认上屏。")
                    .into();
            }
            if dirty && ui.button("撤销卡组修改").clicked() {
                self.revert();
                self.note.clear();
            }
            if ui
                .add_enabled(valid, egui::Button::new("导出卡组…"))
                .clicked()
                && let Some(file) = dialog().set_file_name("show.orange-cards").save_file()
            {
                self.note = self
                    .export(&file)
                    .err()
                    .unwrap_or("已导出信息卡列表。")
                    .into();
            }
            if ui
                .button("宠物街回应卡示例")
                .on_hover_text("先保存这四张卡，再在投票题单中载入配套的宠物街回应题单。")
                .clicked()
            {
                match Deck::from_json(include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../assets/templates/PetStreetAnswers.orange-cards"
                ))) {
                    Ok(deck) => self.importing = Some(deck),
                    Err(msg) => self.note = msg.into(),
                }
            }
            if ui.button("载入卡组…").clicked()
                && let Some(file) = dialog().pick_file()
            {
                match storage::read(&file) {
                    Ok(deck) => self.importing = Some(deck),
                    Err(reason) => self.note = reason.into(),
                }
            }
            if self
                .room
                .as_ref()
                .is_some_and(|r| matches!(r.saved, Ok(Some(_))))
                && ui.button("清除已保存卡组…").clicked()
            {
                self.clearing = true;
            }
        });
        if self.deck.cards.iter().any(|card| card.scroll.is_some()) {
            ui.weak("此卡组需用支持滚动字幕条的版本打开。");
        }
        ui.weak("保存、备份和导出的卡组包含文字原文，分享前请核对。房间移交默认不含卡组。");
    }

    fn edit(
        &mut self,
        ui: &mut egui::Ui,
        resolution: Resolution,
        materials: &[Card],
        state: Option<&Value>,
        output: &Output<'_>,
    ) {
        if let Some(deck) = &self.importing {
            ui.strong(format!("载入卡组 · {}", summary(deck)));
            for (i, c) in deck.cards.iter().enumerate() {
                ui.label(format!(
                    "{}. {} {} · {} 秒{}",
                    i + 1,
                    c.title,
                    c.text,
                    c.seconds,
                    c.motion_label()
                ));
            }
            ui.weak("将替换当前编辑列表，已保存的卡组不变。");
            if ui.button("确认载入卡组").clicked() {
                let incoming = self.importing.take().unwrap();
                self.reset(incoming);
                self.note = "已载入，请核对后保存。".into();
            } else if ui.button("放弃载入").clicked() {
                self.importing = None;
            }
            return;
        }
        if self.clearing {
            ui.label("清除已保存的卡组和当前编辑列表？已在播的卡片不受影响。");
            if ui.button("确认清除卡组").clicked() {
                self.note = self
                    .clear_saved(output)
                    .err()
                    .unwrap_or("已清除本房间卡组。")
                    .into();
                self.clearing = false;
            }
            if ui.button("保留卡组").clicked() {
                self.clearing = false;
            }
            return;
        }
        self.entries(ui, materials);
        self.files(ui, output);
        if self.deck.cards.is_empty() {
            return;
        }
        let ready = state
            .is_some_and(|s| s["card"]["deck_version"] == 1 && Stamp::read(s).is_some())
            && self.pending.is_none();
        let current = self.deck.cards[self.selected].validate(None).is_ok();
        let mut mode = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(current, egui::Button::new("预览选中卡"))
                .clicked()
            {
                mode = Some(Mode::Inspect);
            }
            if state.is_some() {
                if ui
                    .add_enabled(ready && current, egui::Button::new("核对单张上屏…"))
                    .clicked()
                {
                    mode = Some(Mode::Single);
                }
                if ui
                    .add_enabled(
                        ready && self.deck.validate().is_ok(),
                        egui::Button::new("核对整组轮播…"),
                    )
                    .clicked()
                {
                    mode = Some(Mode::Rotation);
                }
            }
        });
        if let Some(mode) = mode {
            match Review::new(ui.ctx(), &self.deck, self.selected, resolution, mode, state) {
                Ok(r) => {
                    self.review = Some(r);
                    self.note.clear();
                }
                Err(reason) => self.note = reason.into(),
            }
        }
    }
}

impl Panel {
    fn confirmation(
        &mut self,
        ui: &mut egui::Ui,
        resolution: Resolution,
        state: Option<&Value>,
        output: &mut Output<'_>,
    ) {
        let Some(review) = &mut self.review else {
            return;
        };
        if !review.current(&self.deck, state, resolution) {
            self.review = None;
            self.note = "场次、场景或卡组已变化，请重新核对。".into();
            return;
        }
        let mut open = true;
        let mut close = false;
        let mut submit = false;
        egui::Window::new("卡组预览与确认").id(egui::Id::new("card-deck-review"))
            .open(&mut open).default_width(540.).vscroll(true).show(ui.ctx(),|ui|{
                let count=review.frozen.cards.len();
                let spec=&review.image.spec;
                ui.strong(format!("第 {} / {count} 张 · {} 秒",review.index+1,spec.seconds));
                ui.label(format!("{}  {}",spec.title,spec.text));
                review.image.draw_animated(ui);
                if review.mode!=Mode::Inspect && let Some(s)=state{
                    ui.push_id(("read-card",review.index),|ui|super::narration::choose(ui,s,&mut review.spoken[review.index]));
                }
                if review.mode!=Mode::Single{
                    let mut page=review.index;
                    ui.horizontal_wrapped(|ui|{
                        if ui.add_enabled(review.index>0,egui::Button::new("上一张")).clicked(){page-=1;}
                        if ui.add_enabled(review.index+1<count,egui::Button::new("下一张")).clicked(){page+=1;}
                        ui.weak(format!("已预览 {} / {count}",review.visited.iter().filter(|v|**v).count()));
                    });
                    if page!=review.index{
                        self.note=review.page(ui.ctx(),page).err().unwrap_or_default().into();
                    }
                }
                if review.mode!=Mode::Inspect{
                    if review.mode==Mode::Rotation{
                        ui.label(summary(&review.frozen));
                        ui.weak("请逐张核对。从第一张开始，间隔内不显示信息卡。最后一轮结束时自动撤下，直播继续。");
                    }
                    if state.is_some_and(|s|s["card"]["id"].is_string()){
                        ui.colored_label(ui.visuals().warn_fg_color,"确认后会替换正在显示的信息卡或整组轮播。");
                    }
                    let count=review.spoken.iter().filter(|v|**v).count();
                    let label=match (review.mode==Mode::Rotation,count>0) {
                        (true,true)=>{
                            let positions=review.spoken.iter().enumerate().filter(|(_,v)|**v).map(|(i,_)|(i+1).to_string()).collect::<Vec<_>>().join("、");
                            ui.strong(format!("每轮朗读第 {positions} 张，共 {count} 张。"));
                            "确认轮播并朗读所选正文"
                        },
                        (false,true)=>"确认单张上屏并朗读",
                        (true,false)=>"确认开始信息卡轮播",
                        (false,false)=>"确认单张上屏",
                    };
                    if ui.add_enabled(review.ready(),egui::Button::new(label)).clicked(){submit=true;}
                }
                if ui.button("返回卡组编辑").clicked(){close=true;}
                if !self.note.is_empty(){ui.label(&self.note);}
            });
        if !open || close {
            self.review = None;
            return;
        }
        if submit && let Some(s) = state {
            let result = (|| -> Result<String> {
                let id = nonce()?;
                let command = review.command(&self.deck, s, &id)?;
                if !output.send(command) {
                    return Err("控制请求繁忙，请稍后重试");
                }
                Ok(id)
            })();
            match result {
                Ok(id) => {
                    self.pending = Some((id, Instant::now()));
                    self.review = None;
                    self.note = "已提交卡组，请查看节目监看。".into();
                }
                Err(reason) => self.note = reason.into(),
            }
        }
    }
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        resolution: Resolution,
        materials: &[Card],
        live: Option<(&Run, &Value)>,
        manual_open: bool,
    ) {
        self.show_with(
            ui,
            resolution,
            materials,
            live.map(|(_, s)| s),
            manual_open,
            Output::Studio(live.map(|(run, _)| run)),
        );
    }
    pub(crate) fn show_with(
        &mut self,
        ui: &mut egui::Ui,
        resolution: Resolution,
        materials: &[Card],
        state: Option<&Value>,
        manual_open: bool,
        mut output: Output<'_>,
    ) {
        if let Some(s) = state {
            self.controls(ui, s, &mut output);
            if let Some((token, submitted)) = &self.pending {
                if s["card"]["id"].as_str() == Some(token.as_str()) {
                    self.pending = None;
                    self.note.clear();
                } else if submitted.elapsed() >= Duration::from_secs(4) {
                    self.pending = None;
                    self.note = "未确认卡组上屏，请核对当前状态。".into();
                }
            }
        } else {
            self.pending = None;
        }
        if manual_open {
            self.cancel_review();
        }
        let dirty = if self.dirty() { " · 未保存" } else { "" };
        egui::CollapsingHeader::new(format!("信息卡编排 · {} 张{dirty}", self.deck.cards.len()))
            .id_salt("studio-card-deck")
            .show(ui, |ui| {
                ui.weak("这里是手动信息卡列表。编辑不会修改正在播出的内容。");
                ui.add_enabled_ui(self.review.is_none() && !manual_open, |ui| {
                    self.edit(ui, resolution, materials, state, &output);
                });
                if !self.note.is_empty() {
                    ui.label(&self.note);
                }
            });
        self.confirmation(ui, resolution, state, &mut output);
    }
}

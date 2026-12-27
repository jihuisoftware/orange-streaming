use crate::dialogue::{Dialogue, Exchange, Reply};
use crate::microphone::{Input, Microphone};
use crate::room::{Room, RoomStore};
use crate::speech::{Progress, Speech};
use eframe::egui::{self, Color32, RichText, Sense, Vec2};
use orange_program::{Performance, Replay};
use std::error::Error;
use std::time::{Duration, Instant};

const INK: Color32 = Color32::from_rgb(34, 39, 38);
const ACCENT: Color32 = Color32::from_rgb(201, 75, 25);

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Team,
    Programme,
    Rooms,
    Rehearsal,
    Live,
    History,
}

#[derive(Clone, Copy)]
enum LeaveDrafts {
    Close,
    Create,
    Switch(i64, View),
}

pub struct Studio {
    leave_drafts: Option<LeaveDrafts>,
    output: crate::listening::Settings,
    presenter: crate::presenter::Editor,
    team: crate::team::Panel,
    editor: crate::programme::Editor,
    template: Option<(String, orange_program::rundown::Rundown, String)>,
    mic: Microphone,
    characters: crate::characters::Characters,
    view: View,
    past: crate::history::History,
    overview: crate::history::Overview,
    navigation: Option<(i64, View)>,
    creating: bool,
    new_title: String,
    room_error: String,
    quick: crate::production::worker::trial::Panel,
    notices: crate::notices::Panel,
    handoff: crate::scene_studio::transfer::Panel,
    relay: Option<crate::relay::Relay>,
    relay_error: String,
    store: RoomStore,
    room: Room,
    status: String,
    replay: Replay,
    started: Option<Instant>,
    next_event: usize,
    pose: Performance,
    speech: Speech,
    speaking: bool,
    speech_mouth: u8,
    speech_origin: Option<u64>,
    speech_sample: Option<u64>,
    speech_status: String,
    dialogue: Dialogue,
    models: Vec<String>,
    model: String,
    question: String,
    model_busy: bool,
    reference_codes: Vec<String>,
    chat_status: String,
    pending_question: Option<String>,
    waiting_for_speech: Option<Exchange>,
    history: Vec<Exchange>,
}

impl Studio {
    pub fn open(cc: &eframe::CreationContext<'_>) -> Result<Self, Box<dyn Error + Send + Sync>> {
        crate::install_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_visuals(egui::Visuals::light());
        let store = RoomStore::open()?;
        let room = store.load()?;
        let characters = crate::characters::Characters::open(&store, &cc.egui_ctx)?;
        let replay: Replay =
            serde_json::from_str(include_str!("../../../fixtures/rehearsal.json"))?;
        replay.validate()?;
        let prefs = store.monitor_prefs()?;
        let speech = Speech::spawn();
        speech.set_output(&prefs);
        Ok(Self {
            output: crate::listening::Settings::new(prefs),
            presenter: Default::default(),
            team: Default::default(),
            editor: Default::default(),
            template: None,
            mic: Microphone::default(),
            characters,
            view: View::Rooms,
            past: Default::default(),
            overview: Default::default(),
            navigation: None,
            creating: false,
            new_title: String::new(),
            room_error: String::new(),
            quick: Default::default(),
            notices: Default::default(),
            handoff: Default::default(),
            relay: None,
            leave_drafts: None,
            relay_error: String::new(),
            store,
            room,
            replay,
            status: "草稿已载入".into(),
            started: None,
            next_event: 0,
            pose: Performance::default(),
            speech,
            speaking: false,
            speech_mouth: 0,
            speech_origin: None,
            speech_sample: None,
            speech_status: String::new(),
            dialogue: Dialogue::open()?,
            models: Vec::new(),
            model: String::new(),
            question: String::new(),
            model_busy: false,
            reference_codes: Vec::new(),
            chat_status: String::new(),
            pending_question: None,
            waiting_for_speech: None,
            history: Vec::new(),
        })
    }

    fn open_studio(&mut self) {
        if let Err(e) = std::env::current_exe()
            .and_then(|exe| crate::child_window(exe, "--scene-studio").spawn())
        {
            self.room_error = format!("无法打开场景制作窗口。{e}");
        }
    }
    fn start_strip(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui|{
            ui.horizontal_wrapped(|ui|{
                ui.strong("快速开始");
                if ui.button("本机试录 10 秒").clicked(){self.quick.open();}
                if ui.button("制作普通节目").clicked(){self.open_studio();}
                if ui.button("资料管理").on_hover_text("在独立窗口备份、校验或还原本机资料").clicked()
                    && let Err(e)=crate::profile::manager::launch(){self.room_error=format!("无法打开资料管理。{e}");}
                if ui.button("排练虚拟角色").clicked(){
                    self.navigation=Some((self.room.id,View::Rehearsal));
                    ui.ctx().request_repaint();
                }
                if ui.button("打开直播中控").clicked(){
                    self.navigation=Some((self.room.id,View::Live));
                    ui.ctx().request_repaint();
                }
            });
            ui.weak("首次使用可先试录测试图，检查视频、音频与写盘。普通节目无需角色、模型或 OBS。");
            ui.weak("虚拟角色可先在排练中选择监听设备和本机模型。已有编码节目可在直播中控选择外部接流。");
        });
    }
    fn update_clock(&mut self) {
        let Some(started) = self.started else { return };
        let sample =
            started.elapsed().as_nanos() * u128::from(self.replay.sample_rate) / 1_000_000_000;
        while let Some(event) = self.replay.events.get(self.next_event) {
            if u128::from(event.sample) > sample {
                break;
            }
            self.pose.apply(event);
            self.next_event += 1;
        }
        if sample >= u128::from(self.replay.duration_samples) {
            self.stop();
        }
    }

    fn stop(&mut self) {
        self.reference_codes.clear();
        self.speech_origin = None;
        self.speech_sample = None;
        self.characters.invalidate_pose();
        self.dialogue.cancel();
        self.model_busy = false;
        self.pending_question = None;
        self.waiting_for_speech = None;
        self.chat_status.clear();
        self.speech.cancel();
        self.speaking = false;
        self.speech_mouth = 0;
        self.speech_status.clear();
        self.started = None;
        self.pose = Performance::default();
        self.next_event = 0;
    }

    fn host_profile(&self) -> orange_program::presenter::Presenter {
        self.characters
            .asset()
            .content_digest()
            .ok()
            .and_then(|key| self.room.rundown.presenters.get(key))
            .cloned()
            .unwrap_or_default()
    }
    fn poll_dialogue(&mut self) {
        let Some(reply) = self.dialogue.poll() else {
            return;
        };
        self.model_busy = false;
        match reply {
            Reply::Clause(_) => {}
            Reply::Warmed(model) => self.chat_status = format!("{model} 已在本机预热"),
            Reply::Models(models) => {
                if !models.contains(&self.model) {
                    self.model = models[0].clone();
                }
                self.models = models;
                self.chat_status.clear();
            }
            Reply::Answer(answer) => {
                let Some(question) = self.pending_question.take() else {
                    return;
                };
                self.chat_status = answer.clone();
                match self.speech.speak_with(&answer, &self.host_profile().voice) {
                    Ok(()) => {
                        self.speaking = true;
                        self.speech_status = "正在合成回答…".into();
                        self.waiting_for_speech = Some(Exchange { question, answer });
                    }
                    Err(e) => self.speech_status = e.to_string(),
                }
            }
            Reply::Error(error) => {
                self.pending_question = None;
                self.chat_status = error;
            }
        }
    }

    fn chat_controls(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.heading("角色对话");
        if ui
            .add_enabled(
                !self.model_busy && !self.speaking,
                egui::Button::new("连接本机 Ollama"),
            )
            .clicked()
        {
            self.dialogue.discover();
            self.model_busy = true;
            self.chat_status = "正在读取本机模型…".into();
        }
        if !self.models.is_empty() {
            egui::ComboBox::from_label("模型")
                .selected_text(&self.model)
                .show_ui(ui, |ui| {
                    for model in &self.models {
                        ui.selectable_value(&mut self.model, model.clone(), model);
                    }
                });
            if ui
                .add_enabled(
                    !self.model_busy && !self.speaking,
                    egui::Button::new("预热所选模型"),
                )
                .on_hover_text("开播前加载模型，本机保留约五分钟。")
                .clicked()
            {
                self.dialogue.warm(&self.model);
                self.model_busy = true;
                self.chat_status = "正在本机加载模型…".into();
            }
        }
        let mut send = false;
        match self.mic.ui(ui) {
            Some(Input::Pressed) => {
                self.stop();
                self.mic.begin(ui.ctx());
            }
            Some(Input::Question(text, auto_send)) => {
                self.question = text;
                send = auto_send && !self.model.is_empty();
            }
            None => (),
        }
        ui.add(
            egui::TextEdit::multiline(&mut self.question)
                .desired_rows(2)
                .hint_text("向当前角色提问")
                .char_limit(800),
        );
        if ui
            .add_enabled(
                !self.question.trim().is_empty() && !self.model.is_empty(),
                egui::Button::new("发送并播报"),
            )
            .clicked()
            || send
        {
            self.mic.cancel();
            self.stop();
            let question = self.question.trim().to_owned();
            let profile = self.host_profile();
            self.reference_codes = self.dialogue.ask_presenter(
                &self.model,
                orange_dialogue::Host {
                    name: self.characters.name(),
                    profile: &profile,
                },
                &self.history,
                &question,
                &self.room.rundown.materials,
                false,
            );
            self.pending_question = Some(question);
            self.question.clear();
            self.model_busy = true;
            self.chat_status = "正在等待本地模型回答…".into();
        }
        ui.label(&self.chat_status);
        if !self.reference_codes.is_empty() {
            ui.label(format!("参考资料：{}", self.reference_codes.join("、")));
        }
    }
}

impl eframe::App for Studio {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.mic.guard(ctx);
        self.update_clock();
        self.poll_dialogue();
        for progress in self.speech.updates() {
            match progress {
                Progress::Playing { mouth, sample_48k } => {
                    let origin = *self.speech_origin.get_or_insert_with(|| {
                        self.characters.program_sample().saturating_sub(sample_48k)
                    });
                    self.speech_sample = Some(origin + sample_48k);
                    self.speech_mouth = mouth;
                    self.speech_status = "正在播报".into();
                }
                Progress::Finished => {
                    self.speech_origin = None;
                    self.speech_sample = None;
                    self.speaking = false;
                    self.speech_mouth = 0;
                    self.speech_status = "播报已结束".into();
                    if let Some(exchange) = self.waiting_for_speech.take() {
                        if self.history.len() >= 6 {
                            self.history.remove(0);
                        }
                        self.history.push(exchange);
                    }
                }
                Progress::Failed(error) => {
                    self.speech_origin = None;
                    self.speech_sample = None;
                    self.speaking = false;
                    self.speech_mouth = 0;
                    self.speech_status = format!("播报失败：{error}");
                    self.waiting_for_speech = None;
                }
            }
        }
        let dirty_cards = self
            .relay
            .as_ref()
            .is_some_and(crate::relay::Relay::unsaved_cards);
        let dirty_playlist = self
            .relay
            .as_ref()
            .is_some_and(crate::relay::Relay::unsaved_playlist);
        let previous_view = self.view;
        let mut pick = None;
        if let Some((room, view)) = self.navigation.take() {
            pick = Some(room);
            self.view = view;
        }
        let mut changed_room = false;
        egui::TopBottomPanel::top("title").show(ctx, |ui| {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Orange Streaming")
                        .size(22.0)
                        .strong()
                        .color(INK),
                );
                ui.separator();
                egui::ComboBox::from_id_salt("room-picker")
                    .width(136.)
                    .selected_text(&self.room.title)
                    .show_ui(ui, |ui| match self.store.rooms() {
                        Ok(rooms) => {
                            for (id, title) in rooms {
                                if ui
                                    .selectable_label(
                                        id == self.room.id,
                                        if title.is_empty() {
                                            "未命名房间"
                                        } else {
                                            &title
                                        },
                                    )
                                    .clicked()
                                {
                                    pick = Some(id);
                                }
                            }
                        }
                        Err(e) => self.room_error = e.to_string(),
                    });
                if ui.button("新建房间").clicked() {
                    self.template = None;
                    self.creating = true;
                    self.room_error.clear();
                }
                if ui
                    .add_enabled(!self.handoff.visible(), egui::Button::new("导出房间包"))
                    .clicked()
                {
                    self.handoff
                        .legacy(&self.store, &self.room, dirty_cards, dirty_playlist);
                }
                ui.selectable_value(&mut self.view, View::Rooms, "总览");
                ui.selectable_value(&mut self.view, View::Live, "直播中控");
                ui.selectable_value(&mut self.view, View::Rehearsal, "角色排练");
                ui.selectable_value(&mut self.view, View::Programme, "节目单");
                ui.selectable_value(&mut self.view, View::History, "场次记录");
                ui.selectable_value(&mut self.view, View::Team, "团队工作台");
                if ui
                    .button("独立场景制作")
                    .on_hover_text("在新窗口编辑和交换模板，不改变当前房间")
                    .clicked()
                {
                    self.open_studio();
                }
                self.notices.button(ui);
            });
            ui.add_space(8.0);
        });
        self.handoff.show_legacy(ctx);
        self.quick.show(ctx);
        self.notices.show(ctx);
        let mut create = false;
        if self.creating {
            egui::Window::new("新建直播间")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("房间名称");
                    ui.add(egui::TextEdit::singleline(&mut self.new_title).char_limit(80));
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.new_title.trim().is_empty(),
                                egui::Button::new("创建"),
                            )
                            .clicked()
                        {
                            create = true;
                        }
                        if ui.button("取消").clicked() {
                            self.creating = false;
                        }
                    });
                });
        }
        // Keep the desk ticking while the operator decides whether to
        // leave. A blocking dialog could expire the current overlay.
        if dirty_cards || dirty_playlist {
            if create {
                self.leave_drafts = Some(LeaveDrafts::Create);
                create = false;
            } else if let Some(picked) = pick.filter(|id| *id != self.room.id) {
                self.leave_drafts = Some(LeaveDrafts::Switch(picked, self.view));
                self.view = previous_view;
                pick = None;
            }
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.leave_drafts = Some(LeaveDrafts::Close);
            }
            if let Some(action) = self.leave_drafts {
                egui::Modal::new("unsaved-room-drafts".into()).show(ctx, |ui| {
                    ui.heading(match (dirty_cards, dirty_playlist) {
                        (true, true) => "本房间的卡组和场景轮播有未保存的修改",
                        (false, true) => "本房间的场景轮播有未保存的修改",
                        _ => "本房间的卡组有未保存的修改",
                    });
                    ui.label("可返回直播中控的场景制作保存或导出草稿。");
                    if ui.button("保留修改，暂不离开").clicked() {
                        self.leave_drafts = None;
                    }
                    if ui.button("放弃未保存的修改并继续").clicked() {
                        self.leave_drafts = None;
                        match action {
                            LeaveDrafts::Close => {
                                if let Some(relay) = &mut self.relay {
                                    relay.discard_drafts();
                                }
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                            LeaveDrafts::Create => create = true,
                            LeaveDrafts::Switch(id, view) => {
                                pick = Some(id);
                                self.view = view;
                            }
                        }
                    }
                });
            }
        } else {
            self.leave_drafts = None;
        }
        let new_room = if create {
            Some(if let Some((opening, sheet, actor)) = &self.template {
                self.store
                    .create_template(&self.new_title, opening, sheet, actor)
            } else {
                self.store.create(&self.new_title)
            })
        } else {
            pick.filter(|id| *id != self.room.id)
                .map(|id| self.store.select(id).map_err(Into::into))
        };
        if let Some(result) = new_room {
            match result.and_then(|r| {
                Ok((
                    r,
                    crate::characters::Characters::open(&self.store, ctx)?,
                    self.store.monitor_prefs()?,
                ))
            }) {
                Ok((room, characters, prefs)) => {
                    self.stop();
                    self.speech.set_output(&prefs);
                    self.output = crate::listening::Settings::new(prefs);
                    self.mic = Microphone::default();
                    self.relay = None;
                    self.relay_error.clear();
                    self.room = room;
                    self.characters = characters;
                    self.history.clear();
                    self.question.clear();
                    self.room_error.clear();
                    self.new_title.clear();
                    self.template = None;
                    self.editor = Default::default();
                    self.creating = false;
                    if create && self.view == View::Team {
                        self.view = View::Rehearsal;
                    }
                    self.status = "草稿已载入".into();
                    self.past = Default::default();
                    changed_room = true;
                }
                Err(e) => {
                    self.room_error = format!("无法切换房间：{e}");
                    let _ = self.store.select(self.room.id);
                }
            }
        }
        if previous_view != self.view || changed_room {
            if previous_view == View::Team {
                self.team.leave();
            }
            if previous_view == View::Rooms {
                self.overview.leave();
            }
            self.past.stop_playback();
            self.speech.set_output(&self.output.prefs);
            self.mic.cancel();
            if let Some(relay) = &mut self.relay {
                relay.cancel_input();
            }
            if self.view != View::Rehearsal {
                self.stop();
                self.characters.suspend();
            }
            match self.view {
                View::Live if self.relay.is_none() => {
                    match crate::relay::Relay::open(&mut self.store, &self.model) {
                        Ok(relay) => self.relay = Some(relay),
                        Err(e) => self.relay_error = format!("无法打开直播中控：{e}"),
                    }
                }
                View::History => self.past.refresh(ctx, self.room.id),
                _ => (),
            }
        }
        if !self.room_error.is_empty() {
            egui::TopBottomPanel::top("room-error").show(ctx, |ui| {
                ui.colored_label(ui.visuals().error_fg_color, &self.room_error);
            });
        }
        if self.view == View::Team {
            egui::CentralPanel::default().show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if let Some(team_room) = self.team.show(
                        ui,
                        Some(crate::team::Local {
                            title: &self.room.title,
                            opening: &self.room.opening,
                            rundown: &self.room.rundown,
                        }),
                        Some(self.characters.asset()),
                    ) {
                        let draft = team_room.draft;
                        let key = match team_room.asset {
                            Some(item) => match self.store.add_shared_character(&item) {
                                Ok(key) => key,
                                Err(e) => {
                                    self.room_error = e.to_string();
                                    return;
                                }
                            },
                            None => self.characters.key().to_owned(),
                        };
                        self.template = Some((draft.opening, draft.rundown, key));
                        self.new_title = draft.title.chars().take(80).collect();
                        self.creating = true;
                    }
                });
            });
            return;
        }
        if self.view == View::Rooms {
            egui::CentralPanel::default().show(ctx, |ui| {
                self.start_strip(ui);
                egui::ScrollArea::vertical().show(ui, |ui| match self.store.rooms() {
                    Ok(rooms) => {
                        if let Some((id, live)) = self.overview.show(ui, &rooms) {
                            self.navigation =
                                Some((id, if live { View::Live } else { View::Rehearsal }));
                            ctx.request_repaint();
                        }
                    }
                    Err(e) => {
                        ui.label(e.to_string());
                    }
                })
            });
            return;
        }
        if self.view == View::History {
            egui::CentralPanel::default().show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.past.show(ui, self.room.id));
            });
            self.past.playback(
                ctx,
                self.relay
                    .as_ref()
                    .is_some_and(crate::relay::Relay::has_session),
            );
            if let Some(review) = self.past.reuse.take() {
                self.past.stop_playback();
                self.editor.review(review);
                self.view = View::Programme;
                ctx.request_repaint();
            }
            if let Some(template) = self.past.template.take() {
                self.template = Some(template);
                self.creating = true;
                self.new_title = format!("{} 节目副本", self.room.title);
            }
            return;
        }
        if self.view == View::Programme {
            egui::CentralPanel::default().show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if let Some(action) =
                        self.editor
                            .show(ui, &mut self.store, &mut self.room, self.speaking)
                    {
                        self.stop();
                        if let crate::programme::Audition::Speak(text) = action {
                            match self.speech.speak_with(&text, &self.host_profile().voice) {
                                Ok(()) => {
                                    self.speaking = true;
                                    self.speech_status = "正在试听本段…".into();
                                }
                                Err(e) => self.speech_status = e.to_string(),
                            }
                        }
                    }
                    if !self.speech_status.is_empty() {
                        ui.label(&self.speech_status);
                    }
                })
            });
            if self.speaking {
                ctx.request_repaint_after(Duration::from_millis(35));
            }
            return;
        }
        if self.view == View::Live {
            egui::CentralPanel::default().show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if let Some(relay) = &mut self.relay {
                        relay.show(
                            ui,
                            &mut self.store,
                            self.characters.asset(),
                            self.characters.name(),
                            &mut self.room,
                            &mut self.output,
                        );
                    } else {
                        ui.label(&self.relay_error);
                    }
                });
            });
            return;
        }
        egui::SidePanel::right("room")
            .exact_width(280.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(16.0);
                    ui.heading("节目草稿");
                    let previous = self.characters.key().to_owned();
                    self.characters
                        .controls(ui, &mut self.store, &mut self.room);
                    if self.characters.key() != previous {
                        self.mic.cancel();
                        self.stop();
                        self.history.clear();
                    }
                    ui.add_space(12.0);
                    ui.label("房间名称");
                    let title_changed = ui.text_edit_singleline(&mut self.room.title).changed();
                    ui.add_space(10.0);
                    ui.label("开场词");
                    let opening_changed = ui
                        .add(
                            egui::TextEdit::multiline(&mut self.room.opening)
                                .desired_width(f32::INFINITY)
                                .desired_rows(5),
                        )
                        .changed();
                    ui.collapsing("排练监听设备与音量", |ui| {
                        if self.output.show(ui, &self.store) {
                            self.speech.set_output(&self.output.prefs);
                        }
                    });
                    let presenter_changed =
                        self.characters.asset().content_digest().is_ok_and(|key| {
                            self.presenter
                                .show(ui, &mut self.room.rundown, key, std::iter::empty())
                        });
                    if presenter_changed {
                        self.mic.cancel();
                        self.stop();
                        self.history.clear();
                    }
                    if title_changed || opening_changed || presenter_changed {
                        self.status = match self.store.save(&mut self.room) {
                            Ok(()) => "草稿已保存".into(),
                            Err(e) => format!("保存失败：{e}"),
                        };
                    }
                    ui.label(&self.status);
                    if ui
                        .add_enabled(
                            !self.room.opening.trim().is_empty(),
                            egui::Button::new("播报开场词"),
                        )
                        .clicked()
                    {
                        self.stop();
                        match self
                            .speech
                            .speak_with(&self.room.opening, &self.host_profile().voice)
                        {
                            Ok(()) => {
                                self.speaking = true;
                                self.speech_status = "正在本机合成中文语音…".into();
                            }
                            Err(e) => self.speech_status = e.to_string(),
                        }
                    }
                    ui.label(&self.speech_status);
                    self.chat_controls(ui);
                });
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(10.0);
            ui.heading(if self.room.title.is_empty() {
                "未命名直播间"
            } else {
                &self.room.title
            });
            ui.add_space(8.0);
            let size = Vec2::new(
                ui.available_width(),
                (ui.available_height() - 70.0).max(120.0),
            );
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let mouth = if self.speaking {
                self.speech_mouth
            } else {
                self.pose.openness()
            };
            self.characters.paint(ui, rect, mouth, self.speech_sample);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new("播放嘴型样本").color(ACCENT))
                    .clicked()
                {
                    self.stop();
                    self.started = Some(Instant::now());
                }
                if ui
                    .add_enabled(
                        self.started.is_some() || self.speaking || self.model_busy,
                        egui::Button::new("打断"),
                    )
                    .clicked()
                {
                    self.stop();
                    self.speech_status = "已打断".into();
                }
                ui.label("3 秒 · 无声动作预演");
            });
        });
        if self.started.is_some() || self.speaking || self.model_busy {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

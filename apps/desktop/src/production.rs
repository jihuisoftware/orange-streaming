//! Frozen launch settings for the independent studio. No platform key, local
//! audio endpoint or capture binding ever enters the portable scene package.
pub(crate) mod automation;
mod background;
pub(crate) mod backup;
pub(crate) mod capacity;
pub(crate) mod chat;
pub(crate) use chat::cards::deck as card_deck;
pub(crate) mod backup_voice;
pub(crate) mod curtain;
pub(crate) mod dashboard;
pub(crate) mod encoder;
pub(crate) mod end_timer;
pub(crate) mod external;
pub(crate) mod gestures;
pub(crate) mod host;
pub(crate) mod input_mute;
pub(crate) mod inputs;
pub(crate) mod media_desk;
pub(crate) mod media_fade;
pub(crate) mod mix_memory;
pub(crate) mod monitor;
pub(crate) mod opening;
pub(crate) mod playlist;
pub(crate) mod preload;
pub(crate) mod prompter;
mod publication;
pub(crate) mod record_keep;
mod record_live;
pub(crate) mod record_move;
pub(crate) mod record_split;
pub(crate) mod record_start;
mod rehearsal;
#[cfg(any(windows, target_os = "macos"))]
mod saved_targets;
pub(crate) mod scene_levels;
pub(crate) mod scene_text;
pub(crate) mod scene_timers;
pub(crate) mod slideshow;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod transition_preview;
mod watch;
#[cfg(windows)]
pub(crate) use watch::continuity;
pub(crate) mod worker;
use crate::relay::scenes::Editor;
use eframe::egui;
use orange_program::output::Platform;
use orange_program::{
    canvas::Canvas,
    preflight::{Report, Status},
    recording::{Container, Recording},
    video::{Profile, Rate, Resolution},
};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::mpsc, time::Duration};

pub(crate) fn audio_plan(ui: &mut egui::Ui, report: &Report) {
    let Some(plan) = &report.audio else { return };
    ui.group(|ui| {
        ui.strong("开场声音去向");
        for (label, bus) in [
            ("推流", plan.stream.as_ref()),
            ("录像", plan.recording.as_ref()),
            ("监听（开启后）", Some(&plan.monitor)),
        ] {
            match bus {
                Some(path) => {
                    ui.label(format!("{label} · {}", path.sources()));
                }
                None => {
                    ui.weak(format!("{label} · 未启用"));
                }
            }
        }
        ui.weak("按当前主场景和调音台设置列出。请另看输入电平、回放录像并核对观看端声音。");
    });
}

pub(crate) fn nonce() -> Result<String, &'static str> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "无法生成本场标识")?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}
#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Destination {
    platform: Platform,
    #[serde(skip)]
    combined: String,
    trust_anchor: Option<orange_credentials::rtmps::TrustAnchor>,
    server: String,
    key: String,
    canvas: Canvas,
}
fn checked_outputs(targets: &[Destination], external: bool) -> Result<Vec<Value>, &'static str> {
    if targets.len() > 16 {
        return Err("每场最多配置 16 路推流目标");
    }
    let mut outputs = Vec::new();
    let mut unique = std::collections::HashSet::new();
    for (index, d) in targets.iter().enumerate() {
        crate::publish_target::ready(&d.combined, &d.key)?;
        let url = orange_program::output::server_url(d.server.trim(), &d.key)
            .map_err(|_| "请填写 RTMP 或 RTMPS 服务器地址和单独的推流码")?;
        if let Some(anchor) = &d.trust_anchor {
            anchor.validate_scope(&url)?;
        }
        if !unique.insert((url.clone(), &d.key)) {
            return Err("同一个推流目标不能发送两次");
        }
        outputs.push(json!({"id":format!("target-{}",index+1),"server":url.as_str(),"stream_key":d.key,"canvas":(!external).then_some(d.canvas),"platform":d.platform,"trust_anchor":d.trust_anchor}));
    }
    Ok(outputs)
}

struct Review {
    frozen: Value,
    rx: mpsc::Receiver<Result<Report, &'static str>>,
    report: Option<Report>,
}
pub(crate) struct Panel {
    exe: PathBuf,
    token: String,
    room_id: i64,
    video_path: Option<PathBuf>,
    open: bool,
    external: bool,
    background: background::Background,
    backup: backup::Picker,
    replacement: backup::Live,
    profile: Profile,
    encoder: encoder::Picker,
    inputs: inputs::Panel,
    recording: Option<Recording>,
    record_live: record_live::Panel,
    destinations: Vec<Destination>,
    target_revision: u64,
    parked: Vec<Destination>,
    defer_publish: bool,
    publication: publication::Desk,
    connection_checks: crate::publish_target::check::Desk,
    reconnect: dashboard::reconnect::Panel,
    #[cfg(any(windows, target_os = "macos"))]
    saved_targets: saved_targets::Local,
    review: Option<Review>,
    planner: capacity::Planner,
    prompter: prompter::Panel,
    timer: end_timer::Panel,
    record_timer: end_timer::Panel,
    media_desk: media_desk::Panel,
    layer_mix: scene_levels::Panel,
    placement: scene_levels::placement::Panel,
    opening_inputs: opening::Opening,
    curtain: curtain::Panel,
    input_mute: input_mute::Panel,
    mix_take: mix_memory::take::Panel,
    mix_memory: mix_memory::Panel,
    captions: crate::programme::captions::live::Panel,
    backup_voice: backup_voice::Panel,
    media_fade: media_fade::Panel,
    slides: slideshow::Panel,
    scene_text: scene_text::Panel,
    scene_timers: scene_timers::Panel,
    ducking: crate::ducking::Live,
    compression: crate::compression::Live,
    marks: crate::history::marks::Live,
    record_move: record_move::Panel,
    instant: crate::history::instant::Live,
    active: Option<worker::Run>,
    chat: chat::Desk,
    card_deck: card_deck::Panel,
    viewer: monitor::View,
    #[cfg(any(windows, target_os = "macos"))]
    observations: crate::viewing::Editor,
    host: host::Draft,
    speaker: host::Live,
    preload: preload::Panel,
    automatic: automation::Panel,
    playlist: playlist::Panel,
    transition: crate::relay::transitions::Panel,
    transition_preview: transition_preview::Preview,
    note: String,
    last_file: Option<String>,
    ending: bool,
    resume: Option<(u64, u64)>,
}
fn canvas(ui: &mut egui::Ui, value: &mut Canvas) {
    for c in [Canvas::Landscape, Canvas::Portrait] {
        ui.selectable_value(value, c, c.label());
    }
}
fn default_recording(directory: PathBuf) -> Recording {
    Recording {
        clean: false,
        directory,
        canvas: Some(Canvas::Landscape),
        segment_seconds: 1800,
        container: Container::Mp4,
        keep_recent: None,
        reserve_mib: 128,
    }
}
pub(crate) fn clean_choice(ui: &mut egui::Ui, enabled: &mut bool) {
    ui.checkbox(enabled, "净版录像");
    if *enabled {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "录像与即时回放将去掉信息卡、播报字幕及标记的图层。下方内容可能露出，请先对比净版。",
        );
        ui.weak("保留来源遮挡、模型署名和备用画面。声音按录像混音发送。同画幅推流需额外一路编码，本场录像画幅固定。");
    }
}

fn recording_limits(ui: &mut egui::Ui, rec: &mut Recording) {
    use orange_program::recording::{MAX_RESERVE_MIB, MIN_RESERVE_MIB};
    ui.collapsing("磁盘空间与保留", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label("预留");
            ui.add(
                egui::DragValue::new(&mut rec.reserve_mib)
                    .range(MIN_RESERVE_MIB..=MAX_RESERVE_MIB)
                    .suffix(" MiB"),
            );
            for (amount, label) in [(128, "128 MiB"), (1024, "1 GiB"), (5120, "5 GiB")] {
                ui.selectable_value(&mut rec.reserve_mib, amount, label);
            }
        });
        ui.weak("低于预留值时停止录像，推流继续。不会提前占用空间。");
        #[cfg(windows)]
        {
            let mut rolling = rec.keep_recent.is_some();
            if ui
                .checkbox(&mut rolling, "本次录制只保留最近的完整分段")
                .changed()
            {
                rec.keep_recent = rolling.then_some(5);
            }
            if let Some(keep) = rec.keep_recent.as_mut() {
                ui.add(egui::DragValue::new(keep).range(1..=100).suffix(" 段"));
            }
        }
    });
    if let Some(keep) = rec.keep_recent {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("除额外保留的文件外，本次录制保留最近 {keep} 个完整分段。更早的完整分段将永久删除，不进回收站。"),
        );
    }
}

pub(crate) fn load_video(path: &std::path::Path) -> orange_sessions::Result<Profile> {
    if !crate::profile::exists(path, false)? {
        return Ok(Profile::default());
    }
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > 4096 {
        return Err("房间视频配置过大".into());
    }
    let profile: Profile = serde_json::from_reader(file)?;
    profile.validate()?;
    Ok(profile)
}

pub(crate) fn save_video(path: &std::path::Path, profile: &Profile) -> orange_sessions::Result<()> {
    profile.validate()?;
    crate::profile::exists(path, false)?;
    let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or("无效配置目录")?)?;
    serde_json::to_writer_pretty(file.as_file_mut(), profile)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

fn cover_command(s: &Value) -> Option<Value> {
    let state = &s["standby"];
    if state["active"] != false || state["pending"] == true {
        return None;
    }
    Some(json!({"command":"set_standby","expected":state["revision"].as_u64()?,"active":true}))
}
impl Panel {
    pub fn new(editor: &mut Editor) -> Result<Self, Box<dyn std::error::Error>> {
        let exe = std::env::current_exe()?.with_file_name(format!(
            "orange-media-worker{}",
            std::env::consts::EXE_SUFFIX
        ));
        let token = nonce()?;
        #[cfg(any(windows, unix))]
        editor.use_capture_scope(&orange_capture::Scope::new(&token, exe.clone()));
        #[cfg(not(any(windows, unix)))]
        let _ = editor;
        Ok(Self {
            exe,
            token,
            room_id: 1,
            video_path: None,
            open: std::env::args_os().any(|arg| arg == "--output"),
            external: false,
            background: Default::default(),
            backup: Default::default(),
            replacement: Default::default(),
            profile: Default::default(),
            encoder: Default::default(),
            inputs: Default::default(),
            recording: None,
            record_live: Default::default(),
            destinations: vec![],
            target_revision: 0,
            parked: vec![],
            defer_publish: false,
            publication: Default::default(),
            connection_checks: Default::default(),
            reconnect: Default::default(),
            #[cfg(any(windows, target_os = "macos"))]
            saved_targets: Default::default(),
            active: None,
            review: None,
            planner: Default::default(),
            prompter: Default::default(),
            timer: Default::default(),
            record_timer: Default::default(),
            media_desk: Default::default(),
            layer_mix: Default::default(),
            placement: Default::default(),
            opening_inputs: Default::default(),
            curtain: Default::default(),
            input_mute: Default::default(),
            mix_take: Default::default(),
            mix_memory: Default::default(),
            captions: Default::default(),
            backup_voice: Default::default(),
            media_fade: Default::default(),
            slides: Default::default(),
            scene_text: Default::default(),
            scene_timers: Default::default(),
            ducking: Default::default(),
            compression: Default::default(),
            marks: Default::default(),
            record_move: Default::default(),
            instant: Default::default(),
            chat: Default::default(),
            card_deck: Default::default(),
            viewer: Default::default(),
            #[cfg(any(windows, target_os = "macos"))]
            observations: Default::default(),
            host: Default::default(),
            speaker: Default::default(),
            preload: Default::default(),
            automatic: Default::default(),
            playlist: Default::default(),
            transition: Default::default(),
            transition_preview: Default::default(),
            note: String::new(),
            last_file: None,
            ending: false,
            resume: None,
        })
    }
    pub fn bind_room(&mut self, id: i64, path: &std::path::Path) {
        self.planner = Default::default();
        self.prompter = Default::default();
        self.timer = Default::default();
        self.record_timer = Default::default();
        self.opening_inputs = Default::default();
        self.curtain = Default::default();
        self.room_id = id;
        self.playlist = playlist::Panel::for_room(path);
        self.card_deck = card_deck::Panel::for_room(path);
        self.playlist.sync_cards(self.card_deck.saved_cards());
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.saved_targets = saved_targets::Local::for_room(path, id);
        }
        self.host_profile(path);
        let video = path.join("video.json");
        match load_video(&video) {
            Ok(profile) => self.profile = profile,
            Err(_) => {
                self.note = "本房间视频规格无法读取，已使用默认值。原文件未修改。".into();
                self.profile = Profile::default();
                return;
            }
        }
        self.video_path = Some(video);
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn review_script(&mut self, review: crate::programme::reuse::Review) {
        self.host.review(review);
        if self.busy() || self.external {
            self.note = "已选节目版本。请在停止输出并切回场景后，打开虚拟主持设置核对。".into();
        }
    }
    pub fn host_profile(&mut self, path: &std::path::Path) {
        self.host = host::Draft::open(path);
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn team_source<'a>(&'a self, title: &'a str) -> Option<crate::team::Local<'a>> {
        self.host.team_source(title)
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn preferred_actor(&self) -> Option<&str> {
        self.host.preferred_actor()
    }
    pub(crate) fn unsaved_cards(&self) -> bool {
        self.card_deck.dirty()
    }
    pub(crate) fn unsaved_playlist(&self) -> bool {
        self.playlist.dirty()
    }
    pub fn unsaved_host(&self) -> bool {
        self.host.dirty()
    }
    pub fn busy(&self) -> bool {
        self.active.is_some()
    }
    fn config(&self, editor: &Editor, session: &str) -> Result<Value, &'static str> {
        let key = if self.external {
            nonce()?
        } else {
            session.to_owned()
        };
        self.freeze(editor, session, &key)
    }
    fn freeze(&self, editor: &Editor, session: &str, key: &str) -> Result<Value, &'static str> {
        #[cfg(any(windows, target_os = "macos"))]
        if self.saved_targets.pending() {
            return Err("请先确认或取消推流目标操作");
        }
        if self.rehearsing() {
            if !self.destinations.is_empty() {
                return Err("排练时不能推流，请重新检查输出设置");
            }
            if self.recording.is_none() {
                return Err("仅录不推已开启，请先选择录像目录");
            }
        }
        if self.recording.is_none() && self.destinations.is_empty() {
            return Err("请先选择录像目录或添加推流目标");
        }
        if self.staged() && self.recording.is_none() {
            return Err("先录后推需要录像目录，请选择目录或取消先录后推");
        }
        let mut recording = self.recording.clone();
        if let Some(rec) = &mut recording {
            if self.external {
                rec.clean = false;
                rec.canvas = None;
            }
            rec.validate(!self.external)?;
        }
        let outputs = checked_outputs(&self.destinations, self.external)?;
        if self.external {
            if key.len() != 32
                || !key.bytes().all(|b| b.is_ascii_hexdigit())
                || key == session
                || key == self.token
            {
                return Err("请重新生成本场接流码");
            }
            let mut config = json!({
                "session":{"id":session,"room_id":self.room_id,"revision":1,"title":"外部 RTMP 节目","actor_key":"external"},
                "listen":"127.0.0.1:0","app":"live","stream_key":key,
                "control_listen":"127.0.0.1:0","control_token":self.token,
                "destinations":outputs,"recording":recording
            });
            if self.staged() {
                config["defer_publish"] = true.into();
            }
            if let Some(seconds) = self.timer.seconds() {
                config["end_after_secs"] = seconds.into();
            }
            return Ok(config);
        }
        self.profile.validate()?;
        self.host.standby().validate()?;
        let scene = editor
            .ready()
            .ok_or("请等待草稿保存及预览就绪，核对画面、设备和素材")?;
        let mut host = self.host.freeze(editor, scene.host())?;
        if self.host.enabled
            && let Some(host) = host.as_mut()
        {
            host["model_threads"] = json!(self.speaker.model_threads());
        }
        let actor_key = host
            .as_ref()
            .and_then(|_| editor.programme_host()?.content_digest().ok())
            .unwrap_or("scene");
        let mix = editor.studio_mix()?;
        if !mix.valid() {
            return Err("请检查音频设备与增益设置");
        }
        let mut config = json!({
            "session":{"id":session,"room_id":self.room_id,"revision":1,"title":scene.name,"actor_key":actor_key},
            "listen":"127.0.0.1:0","app":"studio","stream_key":session,
            "control_listen":"127.0.0.1:0","control_token":self.token,
            "standby":self.host.standby(),"video":self.profile,"scene":scene,"captures":scene.bindings(),"scene_host":host,
            "destinations":outputs,"recording":recording,"mix":mix
        });
        if self.staged() {
            config["defer_publish"] = true.into();
        }
        if let Some(seconds) = self.timer.seconds() {
            config["end_after_secs"] = seconds.into();
        }
        if let Some(backup) = &self.backup.selected {
            config["local_backup"] = json!(backup);
        }
        self.opening_inputs.masks.check_outputs(|c| {
            self.destinations.iter().any(|d| d.canvas == c)
                || self.recording.as_ref().and_then(|r| r.canvas) == Some(c)
        })?;
        opening::apply(&mut config, &self.opening_inputs);
        Ok(config)
    }
    fn check(&mut self, editor: &Editor, ctx: &egui::Context) -> Result<(), &'static str> {
        let frozen = self.config(editor, &nonce()?)?;
        let exe = self.exe.clone();
        let request = frozen.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("studio-preflight".into())
            .spawn(move || {
                let _ = tx.send(worker::inspect(&exe, &request));
                ctx.request_repaint();
            })
            .map_err(|_| "无法启动检查")?;
        self.review = Some(Review {
            frozen,
            rx,
            report: None,
        });
        self.note.clear();
        Ok(())
    }
    fn confirm(&mut self, editor: &Editor, ctx: &egui::Context) -> Result<(), &'static str> {
        if self.busy() {
            return Err("已有节目正在输出");
        }
        let r = self.review.take().ok_or("请先检查本场设置")?;
        if !r.report.as_ref().is_some_and(Report::ready) {
            return Err("开播检查未通过");
        }
        let session = r.frozen["session"]["id"].as_str().ok_or("缺少场次标识")?;
        if self.freeze(
            editor,
            session,
            r.frozen["stream_key"].as_str().ok_or("缺少本场接流码")?,
        )? != r.frozen
        {
            return Err("场景、输出或设备已更改，请重新检查");
        }
        self.active = Some(worker::Run::start(self.exe.clone(), r.frozen, ctx.clone())?);
        self.publication = Default::default();
        // The active worker owns its frozen choice. Never carry a deletion
        // policy forward to a subsequent recording or session.
        if let Some(rec) = &mut self.recording {
            rec.keep_recent = None;
            rec.clean = false;
        }
        self.timer = Default::default();
        self.record_timer = Default::default();
        self.chat = chat::Desk::new(&self.destinations, 0);
        if !self.external && self.host.enabled {
            self.chat.bind_materials(self.host.studio_materials());
        }
        self.viewer = Default::default();
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.observations = Default::default();
        }
        self.speaker.new_session();
        self.last_file = None;
        self.note.clear();
        self.ending = false;
        self.resume = None;
        Ok(())
    }
    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        if !self.busy() && !self.external {
            ui.toggle_value(&mut self.host.visible, "虚拟主持");
            if self.host.enabled {
                ui.weak("本场启用主持");
            }
        }
        ui.toggle_value(&mut self.open, "录制与推流");
        self.prompter.button(ui);
        if self.unsaved_cards() {
            ui.weak("卡组未保存");
        }
        if self.unsaved_playlist() {
            ui.weak("轮播未保存")
                .on_hover_text("在本机场景的「场景轮播」中保存到房间或撤销修改。");
        }
        if !self.open || self.active.is_some() || self.rehearsing() {
            self.connection_checks.reset();
        }
        if !self.open {
            self.publication.cancel();
            self.timer.clear_review();
            self.playlist.clear_review();
            self.automatic.clear();
        }
        #[cfg(any(windows, target_os = "macos"))]
        if !self.open {
            self.saved_targets.cancel();
        }
        if self.rehearsing() {
            ui.strong("仅录不推");
        }
        if let Some(run) = &self.active {
            let status = run.state();
            let source = status.snapshot["source"].as_str();
            if run.stopping() {
                ui.label("正在结束输出…");
            } else {
                ui.colored_label(
                    egui::Color32::from_rgb(255, 170, 99),
                    if status.stale() {
                        "状态更新超时"
                    } else if self.external && status.snapshot.is_object() {
                        external::status(&status.snapshot)
                    } else if status.snapshot["standby"]["active"] == true {
                        "静音备用中"
                    } else if source == Some("publishing") {
                        "节目运行中"
                    } else {
                        "正在启动输出…"
                    },
                );
                if !status.stale() {
                    input_mute::summary(ui, &status.snapshot["mix"]);
                    if let Some(timer) = end_timer::status(&status.snapshot) {
                        end_timer::countdown(ui, timer, status.age());
                    }
                    if let Some(start) = record_start::status(&status.snapshot) {
                        record_start::countdown(ui, start, status.age());
                    }
                    if let Some(label) = automation::summary(&status.snapshot) {
                        ui.strong(label);
                    }
                    let (label, warn) = dashboard::headline(&status.snapshot);
                    if !label.is_empty() {
                        ui.colored_label(if warn{ui.visuals().warn_fg_color}else{ui.visuals().strong_text_color()},label)
                            .on_hover_text("分母是已启用的目标。仅统计最近 3 秒有发送进度的线路。平台核验只显示当前连接最新一次人工登记的音画结果。");
                    }
                }
                if self.host.enabled && !status.stale() {
                    let hand = &status.snapshot["handoff"];
                    if hand["pending"] == true {
                        ui.label("交接中…");
                    } else if hand["human"] == true {
                        ui.strong("真人接管中");
                    } else if hand["human"] == false {
                        ui.label("真人接管 F7");
                    }
                }
                if self.ending {
                    ui.strong(if self.destinations.is_empty() {
                        if self.external {
                            "停止接流并结束本场录像？"
                        } else {
                            "结束本场录像？"
                        }
                    } else {
                        "结束录像和所有推流？"
                    });
                    if ui.button("确认结束本场").clicked() {
                        run.stop();
                        self.viewer = Default::default();
                        self.ending = false;
                    }
                    if ui.button("继续播出").clicked() {
                        self.ending = false;
                    }
                } else if ui.button("结束本场").clicked() {
                    self.ending = true;
                    self.open = true;
                }
            }
        }
    }
    /// Keep the output controls independent of the scroll position in the
    /// editor. Return false when the caller should handle the panel inline.
    pub(crate) fn dock(
        &mut self,
        ctx: &egui::Context,
        editor: &mut Editor,
        allow_take: bool,
    ) -> bool {
        let width = ctx.available_rect().width();
        if !self.open || width < 700. {
            return false;
        }
        let max_width = (width - 360.).clamp(318., 640.);
        let preferred = (width * 0.375).clamp(338., 480.).min(max_width);
        egui::SidePanel::right("studio-output-dock")
            .default_width(preferred)
            .width_range(318. ..=max_width)
            .resizable(true)
            .frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(10))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.heading(if self.busy() {
                        "播出中控"
                    } else {
                        "录制与推流"
                    });
                    if !self.busy() {
                        let configured = match (self.recording.is_some(), self.destinations.len()) {
                            (false, 0) => "未选择输出".to_owned(),
                            (true, 0) => "仅录制".to_owned(),
                            (_, n) if self.staged() => format!("先录后推 · 预留 {n} 路"),
                            (true, n) => format!("录制 + {n} 路推流"),
                            (false, n) => format!("{n} 路推流"),
                        };
                        ui.weak(configured);
                    }
                });
                ui.separator();
                // Switching to live controls, or opening a cover, should never
                // inherit a scroll offset from the destination configuration.
                let live = self.active.as_ref().map(worker::Run::covered);
                egui::ScrollArea::both()
                    .id_salt(("outputs", self.room_id, live))
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.show(ui, editor, allow_take));
            });
        true
    }
    pub fn show(&mut self, ui: &mut egui::Ui, editor: &mut Editor, allow_take: bool) {
        if self.waiting(ui) {
            return;
        }
        let state = self.active.as_ref().map(worker::Run::state);
        if state
            .as_ref()
            .is_some_and(|s| s.handing_off && s.result.is_none() || s.detached)
        {
            ui.label("正在确认后台继续…");
            ui.ctx().request_repaint_after(Duration::from_millis(75));
            return;
        }
        if let Some(s) = &state {
            if let Some(path) = s.snapshot["recording"]["path"].as_str() {
                self.last_file = Some(path.into());
            }
            if let Some(result) = s.result {
                self.note = match result {
                    Err(e) => e.into(),
                    Ok(()) if s.snapshot["recording"]["state"] == "failed" => {
                        "本场已结束，录像出现错误，请检查最后一段".into()
                    }
                    Ok(()) if s.playlist_ended => "轮播末项已播完，本场推流和录像已结束。".into(),
                    Ok(()) if s.timer_ended => "本场已按倒计时结束，媒体进程已完成收尾。".into(),
                    Ok(()) => "本场输出已结束，媒体进程已退出".into(),
                };
                self.active = None;
                self.record_live = Default::default();
                self.preload = Default::default();
                self.automatic = Default::default();
                if self.background.attached {
                    self.background.attached = false;
                    self.background.canvas = None;
                    self.background.review = None;
                    self.background.retry = result.is_err();
                    self.destinations.clear();
                    if self.background.retry {
                        self.note.push_str("。后台可能仍在输出，请重新连接确认。");
                    }
                }
                self.speaker = Default::default();
                self.chat = Default::default();
                self.host.enabled = false;
                self.open = true;
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(300));
            }
        }
        if let (Some(run), Some(status)) = (&self.active, &state) {
            if status.stale() {
                self.chat.suspend_checks();
            }
            self.chat.tick(&status.snapshot, run);
            self.chat.status_summary(ui);
        }
        let prompt_feed = state
            .as_ref()
            .filter(|_| self.active.as_ref().is_some_and(|run| !run.stopping()))
            .map_or(prompter::Feed::Waiting, prompter::Feed::studio);
        self.prompter.show(
            ui.ctx(),
            self.room_id,
            editor.saved_layouts(),
            self.host.prompt_source(),
            prompt_feed,
        );
        editor.live_output(self.busy());
        if !self.busy() && !self.external && self.host.visible {
            let mut visible = true;
            egui::Window::new("虚拟主持设置")
                .id(egui::Id::new(("host-sheet", self.room_id)))
                .open(&mut visible)
                .default_size([720., 500.])
                .vscroll(true)
                .show(ui.ctx(), |ui| self.host.show(ui, editor));
            self.host.visible &= visible;
        }
        let silence_inputs = !self.external && input_mute::shortcut(ui);
        if silence_inputs
            && let (Some(run), Some(status)) = (&self.active, &state)
            && !run.stopping()
            && status.snapshot["source"] == "publishing"
            && input_mute::status(&status.snapshot["mix"]).is_some()
        {
            self.input_mute.cancel();
            self.open = true;
            run.mute_input(orange_program::mix::input_mute::Input::Both);
        }
        // The emergency key can only request a cover. Restoring audio
        // always needs the explicit confirmation bound to this revision.
        let cover=ui.input(|i|i.focused && i.events.iter().any(|e|matches!(e,
            egui::Event::Key{key:egui::Key::F6,pressed:true,repeat:false,modifiers,..} if modifiers.is_none())));
        if cover
            && !self.external
            && let (Some(run), Some(status)) = (&self.active, &state)
            && !run.stopping()
            && status.snapshot["source"] == "publishing"
        {
            self.resume = None;
            self.open = true;
            if let Some(command) = cover_command(&status.snapshot) {
                run.send(command);
            }
        }
        let takeover=!cover && !silence_inputs && self.host.enabled && !ui.ctx().wants_keyboard_input()
            && ui.input(|i|i.focused && i.events.iter().any(|e|matches!(e,
                egui::Event::Key{key:egui::Key::F7,pressed:true,repeat:false,modifiers,..} if modifiers.is_none())));
        if takeover
            && let (Some(run), Some(status)) = (&self.active, &state)
            && !run.stopping()
            && !status.stale()
        {
            self.open = true;
            self.speaker.change(run, &status.snapshot, true);
        }
        if !self.open
            || self.external
            || cover
            || self.ending
            || silence_inputs
            || state.as_ref().is_none_or(|s| s.stale())
        {
            self.input_mute.cancel();
            self.transition_preview.close();
            self.card_deck.cancel_review();
        }
        let voice = state.as_ref().filter(|status| {
            allow_take
                && !self.chat.editing_card()
                && !self.card_deck.reviewing()
                && self.open
                && !self.external
                && self.host.enabled
                && !self.ending
                && !cover
                && !takeover
                && !silence_inputs
                && !status.stale()
                && self.active.as_ref().is_some_and(|run| !run.stopping())
        });
        self.speaker
            .guard_voice(ui.ctx(), voice.map(|status| &status.snapshot));
        #[cfg(any(windows, target_os = "macos"))]
        if cover || self.active.as_ref().is_none_or(|run| run.stopping()) {
            self.viewer.player.stop();
        }
        if !self.open {
            if let Some(run) = &self.active {
                run.preview(None);
            }
            self.viewer = Default::default();
            return;
        }
        ui.scope(|ui| {
            ui.set_min_width(ui.available_width());
            if let (Some(run), Some(status)) = (&self.active, &state) {
                if self.background.attached{
                    ui.weak("已接回原场次。预览设备、形象与评论授权需重新选择。请先核对节目再切换。");
                }
                if let Some(msg) = status.note {
                    ui.colored_label(ui.visuals().warn_fg_color, msg);
                }
                if !run.stopping() {
                    if status.stale(){
                        self.timer.clear_review();
                        self.playlist.clear_review();
                        self.automatic.clear();
                        self.publication.cancel();
                        self.viewer=Default::default();
                        self.resume=None;
                        ui.colored_label(ui.visuals().warn_fg_color,if self.external {"状态超时，请在上游和平台核对，请勿使用 F6 遮挡外部输入。"}else{"超过 3 秒未收到媒体状态，暂停显示旧读数。可用 F6 请求遮挡，请核对实际输出。"});
                    }else{
                        self.live(ui,status,editor,allow_take && !cover && !takeover && !silence_inputs && !self.ending);
                    }
                }
            } else {
                self.setup(ui, editor);
                if !self.note.is_empty() {
                    ui.label(&self.note);
                }
            }
            if let Some(path) = &self.last_file {
                ui.label(format!("最近录像 · {path}"));
            }
        });
    }
    fn setup(&mut self, ui: &mut egui::Ui, editor: &mut Editor) {
        self.first_show(ui);
        ui.horizontal_wrapped(|ui| {
            ui.strong("节目源");
            let before = self.external;
            ui.selectable_value(&mut self.external, false, "本机场景");
            ui.selectable_value(&mut self.external, true, "外部 RTMP 转推");
            if self.external != before {
                self.review = None;
                self.note.clear();
                if self.external {
                    self.host.enabled = false;
                    self.host.visible = false;
                }
            }
        });
        if self.external {
            ui.label("本机接收 H.264 和 AAC，按原始画幅直接录制或转推。确认启动后提供本场接流地址和接流码。");
            ui.weak("场景草稿、设备、调音台、角色和备用画面不会参与输出。请在上游切场和静音。");
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.strong("节目输出");
                for resolution in Resolution::ALL {
                    ui.selectable_value(
                        &mut self.profile.resolution,
                        resolution,
                        format!("{}p", resolution.short_edge()),
                    );
                }
                for rate in [Rate::Fps25, Rate::Fps30] {
                    ui.selectable_value(
                        &mut self.profile.rate,
                        rate,
                        format!("{} fps", rate.fps()),
                    );
                }
                ui.add(
                    egui::DragValue::new(&mut self.profile.bitrate_kbps)
                        .speed(50.)
                        .range(Profile::MIN_KBPS..=Profile::MAX_KBPS)
                        .suffix(" kbps"),
                );
            });
            self.encoder.show(ui, &mut self.profile);
            if let Some(path) = &self.video_path {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("保存本房间视频规格").clicked() {
                        self.note = match save_video(path, &self.profile) {
                            Ok(()) => "已保存分辨率、帧率、码率及编码器。".into(),
                            Err(_) => "保存视频规格失败，请核对设置和目录权限。".into(),
                        };
                    }
                    if ui.button("恢复默认规格").clicked() {
                        self.profile = Profile::default();
                    }
                });
            }
        }
        ui.add_space(6.);
        ui.separator();
        ui.strong("本地录像");
        ui.horizontal_wrapped(|ui| {
            if ui.button("选择录像目录…").clicked()
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                self.recording = Some(default_recording(path));
            }
            if let Some(rec) = &mut self.recording {
                if !self.external {
                    canvas(ui, rec.canvas.as_mut().unwrap());
                }
                ui.selectable_value(&mut rec.container, Container::Mp4, "MP4");
                ui.selectable_value(&mut rec.container, Container::Flv, "FLV");
                ui.add(
                    egui::DragValue::new(&mut rec.segment_seconds)
                        .range(2..=86400)
                        .suffix(" 秒分段"),
                );
                if ui.button("取消录像").clicked() {
                    self.recording = None;
                }
            } else {
                ui.weak("不录像");
            }
        });
        if let Some(rec) = &mut self.recording {
            if self.external {
                rec.clean = false;
            } else {
                clean_choice(ui, &mut rec.clean);
            }
            recording_limits(ui, rec);
            ui.label(format!(
                "本机录像 · {} · 预留 {} MiB",
                rec.directory.display(),
                rec.reserve_mib
            ));
        }
        ui.add_space(6.);
        ui.separator();
        ui.strong("推流目标");
        self.rehearsal_switch(ui);
        if !self.rehearsing() {
            self.destination_settings(ui);
            self.staged_settings(ui);
            #[cfg(any(windows, target_os = "macos"))]
            if self.manage_saved_targets(ui) {
                return;
            }
        }
        // Keep both basic output choices above optional production tools.
        // A short dock must expose the first destination as well as recording.
        if !self.external {
            ui.separator();
            self.host.standby_settings(ui);
            self.backup.show(ui, || Some(editor.saved_scenes()));
            self.transition_preview.show(
                ui,
                editor,
                &self.profile,
                &mut self.transition,
                &mut self.playlist,
                true,
            );
            self.playlist
                .show(ui, editor, None, true, self.card_deck.saved_cards());
            self.card_deck.show(
                ui,
                self.profile.resolution,
                self.host.studio_materials(),
                None,
                false,
            );
            editor
                .poll_collection()
                .0
                .sync_cards(self.card_deck.saved_cards());
            editor.prepare_polls(ui);
            if self.host.enabled {
                self.speaker.prepare_model(ui);
            }
        }
        self.preflight_settings(ui, editor);
    }

    fn destination_settings(&mut self, ui: &mut egui::Ui) {
        self.connection_checks
            .begin(self.target_revision, self.destinations.len());
        let mut remove = None;
        for (i, d) in self.destinations.iter_mut().enumerate() {
            // A replacement must not inherit the previous rows' edit history.
            ui.push_id(("dest", self.room_id, self.target_revision, i), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("目标 {}", i + 1));
                    egui::ComboBox::from_id_salt("platform")
                        .selected_text(d.platform.name())
                        .show_ui(ui, |ui| {
                            for p in Platform::ALL {
                                ui.selectable_value(&mut d.platform, p, p.name());
                            }
                        })
                        .response
                        .on_hover_text(d.platform.instructions());
                    crate::publish_target::server_input(
                        ui,
                        &mut d.server,
                        &mut d.key,
                        &mut self.note,
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut d.key)
                            .desired_width(160.)
                            .password(true)
                            .hint_text("推流码"),
                    );
                    if !self.external {
                        canvas(ui, &mut d.canvas);
                    }
                    if ui.button("移除").clicked() {
                        remove = Some(i);
                    }
                });
                crate::publish_target::combined(
                    ui,
                    i + 1,
                    &mut d.combined,
                    &mut d.server,
                    &mut d.key,
                    &mut self.note,
                );
                crate::publish_target::trust(
                    ui,
                    i + 1,
                    &d.server,
                    &mut d.trust_anchor,
                    &mut self.note,
                );
                self.connection_checks.show(
                    ui,
                    i + 1,
                    &d.server,
                    !d.combined.is_empty(),
                    d.trust_anchor.as_ref(),
                );
            });
        }
        if let Some(i) = remove {
            self.destinations.remove(i);
            self.connection_checks.reset();
            self.target_revision += 1;
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.destinations.len() < 16,
                    egui::Button::new("添加推流目标"),
                )
                .clicked()
            {
                self.destinations.push(Default::default());
            }
            ui.weak("默认不保存推流码。检查不会连接目标。");
        });
    }

    fn preflight_settings(&mut self, ui: &mut egui::Ui, editor: &Editor) {
        opening::show(
            ui,
            &mut self.opening_inputs,
            !self.external,
            Some(editor),
            &mut self.curtain,
        );
        self.timer.setup(ui);
        ui.add_space(5.);
        ui.separator();
        ui.vertical_centered(|ui| {
            let primary = egui::Button::new(
                egui::RichText::new("检查本场设置")
                    .color(egui::Color32::WHITE)
                    .strong(),
            )
            .min_size(egui::vec2(ui.available_width(), 34.))
            .fill(egui::Color32::from_rgb(16, 105, 125));
            if ui
                .add_enabled(
                    self.review.as_ref().is_none_or(|r| r.report.is_some()),
                    primary,
                )
                .clicked()
                && let Err(e) = self.check(editor, ui.ctx())
            {
                self.note = e.into();
            }
        });
        if let Some(r) = self.review.as_mut()
            && r.report.is_none()
        {
            match r.rx.try_recv() {
                Ok(Ok(report)) => r.report = Some(report),
                Err(mpsc::TryRecvError::Empty) => {
                    ui.label("正在检查素材、设备和编码器…");
                }
                _ => {
                    self.note = "检查进程失败，请确认程序完整".into();
                    self.review = None;
                }
            }
        }
        if let Some(r) = &self.review
            && r.report.is_some()
            && self
                .freeze(
                    editor,
                    r.frozen["session"]["id"].as_str().unwrap_or_default(),
                    r.frozen["stream_key"].as_str().unwrap_or_default(),
                )
                .as_ref()
                .ok()
                != Some(&r.frozen)
        {
            self.review = None;
            self.note = "草稿、设备或目标已变化，请重新检查本场设置。".into();
        }
        if let Some(r) = &self.review
            && let Some(report) = &r.report
        {
            audio_plan(ui, report);
            self.planner.review(ui, report);
            for check in &report.checks {
                if !matches!(check.status, Status::Pass) {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("{} · {}", check.label, check.detail),
                    );
                }
            }
            if report.ready() {
                if let Some(seconds) = self.timer.seconds() {
                    ui.strong(format!(
                        "确认后将在媒体进程就绪 {} 后结束本场。",
                        orange_program::end_timer::duration(seconds)
                    ));
                }
                if !self.destinations.is_empty() {
                    ui.weak("请逐路核对平台和画幅。开始发送后，如平台后台仍在预览，请按平台提示确认开播，并到观看端核验。");
                }
                for (i, d) in self.destinations.iter().enumerate() {
                    if let Some(endpoint) = crate::publish_target::endpoint(&d.server) {
                        let canvas = if self.external {
                            "上游原画"
                        } else {
                            d.canvas.label()
                        };
                        ui.label(format!(
                            "目标 {} · {} · {canvas} · {endpoint}",
                            i + 1,
                            d.platform.name()
                        ));
                        if let Some(anchor) = &d.trust_anchor
                            && let Ok(hash) = anchor.fingerprint()
                        {
                            ui.weak("专用 CA · SHA-256");
                            ui.monospace(hash);
                        }
                    }
                }
                let output_label = if self.staged() {
                    "路预留目标"
                } else {
                    "路推流"
                };
                if self.external {
                    ui.label(format!(
                        "外部节目 · 保持原始编码 · {} {output_label}",
                        self.destinations.len()
                    ));
                } else {
                    ui.label(format!(
                        "{} · {} · {} 个画面采集源 · {} {output_label}",
                        r.frozen["scene"]["name"].as_str().unwrap_or("场景"),
                        self.profile.description(),
                        r.frozen["captures"].as_object().map_or(0, |o| o.len()),
                        self.destinations.len()
                    ));
                    self.host.confirmation(ui, &r.frozen);
                    if r.frozen["recording"]["clean"] == true {
                        let omitted = r.frozen["scene"]["layers"].as_array().map_or(0, |layers| {
                            layers.iter().filter(|l| l["overlay"] == true).count()
                        });
                        ui.colored_label(ui.visuals().warn_fg_color,format!("本场净版录像 · 当前场景排除 {omitted} 个标记图层，不录信息卡与播报字幕。请核对被遮住的内容。"));
                    }
                    if !r.frozen["mix"]["microphone"].is_null() {
                        ui.colored_label(ui.visuals().warn_fg_color, "含本机麦克风");
                    }
                    if !r.frozen["mix"]["system"].is_null() {
                        ui.colored_label(ui.visuals().warn_fg_color, "含本机系统声音与通知");
                    }
                }
                if self.staged() {
                    ui.strong("先录后推 · 启动时不连接推流平台。预留的线路需在中控另行确认。");
                } else if self.rehearsing() {
                    ui.strong("本场不向任何目标推流。排练结束后仍保留此选择。");
                } else {
                    ui.weak("输出期间录制和推流独立运行。关闭时可选择结束本场，或确认在后台继续。确认平台和声音后再开始。");
                }
                let title = if self.rehearsing() && self.external {
                    "确认本机接流并仅录像"
                } else if self.rehearsing() {
                    "确认仅录像排练"
                } else if self.staged() && self.external {
                    "确认接流并录像，暂不推流"
                } else if self.staged() {
                    "确认先录像，暂不推流"
                } else if self.external {
                    "确认启动本机接流"
                } else if self.destinations.is_empty() {
                    "确认开始本地录像"
                } else if self.recording.is_some() {
                    "确认开始录像与推流"
                } else {
                    "确认开始推流"
                };
                if let Some(keep) = self.recording.as_ref().and_then(|r| r.keep_recent) {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("确认后自动删除本次录制超出 {keep} 段的旧完整分段。"),
                    );
                }
                if ui.button(title).clicked()
                    && let Err(e) = self.confirm(editor, ui.ctx())
                {
                    self.note = e.into();
                }
            }
        }
    }
    // A recording-only canvas remains available for monitoring and later
    // recordings even if the reopened controller has no local output draft.
    fn has_canvas(&self, c: Canvas) -> bool {
        self.destinations.iter().any(|d| d.canvas == c)
            || self.recording.as_ref().and_then(|r| r.canvas) == Some(c)
            || self.background.canvas == Some(c)
    }
    fn outputs(&mut self, ui: &mut egui::Ui, s: &Value, fresh: bool) {
        let Some(run) = &self.active else {
            return;
        };
        let resources = serde_json::from_value(s["resources"].clone()).ok();
        crate::resources::live(ui, resources.as_ref());
        if !self.external
            && let Some(edit) = dashboard::silence::controls(
                ui,
                &s["mix"],
                fresh && !self.ending && !run.stopping() && s["source"] == "publishing",
            )
        {
            run.send(json!({"command":"silence_watch","edit":edit}));
        }
        if !self.external
            && let Some(edit) = dashboard::picture::controls(
                ui,
                &s["mix"],
                fresh && !self.ending && !run.stopping() && s["source"] == "publishing",
            )
        {
            run.send(json!({"command":"picture_watch","edit":edit}));
        }
        let rec = &s["recording"];
        if let Some(status) = rec["state"].as_str() {
            if rec["clean"] == true {
                ui.strong("本场使用净版录像 · 即时回放沿用净版");
                ui.weak("同画幅推流时监看显示完整节目。单独录制的画幅显示净版。");
            }
            ui.horizontal_wrapped(|ui|{
                let text=match status{"pausing"=>"正在暂停，保存末段","paused"=>"录像已暂停","recording"=>"录像中","failed"=>"录像失败","stopped"=>"录像已停止","finishing"=>"正在收尾",_=>"等待关键帧"};
                ui.label(format!("{text} · {:.1} 秒 · {} 段",rec["duration_ms"].as_u64().unwrap_or(0) as f64/1000.,rec["parts"].as_u64().unwrap_or(0)));
                if matches!(status,"recording"|"paused")&&ui.button(if status=="paused"{"继续录像"}else{"暂停录像"}).clicked(){
                    run.send(json!({"command":"pause_recording","paused":status!="paused","expected_run":rec["run"]}));
                }
                if let Some(e)=rec["error"].as_str(){ui.colored_label(ui.visuals().error_fg_color,e);}
            });
            if let Some(edit) = record_keep::show(
                ui,
                s["session_id"].as_str(),
                rec,
                !self.ending && !run.stopping(),
            ) {
                run.send(json!({"command":"keep_recording_part","edit":edit}));
            }
            if let Some(edit) = record_split::show(
                ui,
                s["session_id"].as_str(),
                rec,
                !self.ending && !run.stopping(),
            ) {
                run.send(json!({"command":"split_recording","edit":edit}));
            }
            if let Some(edit) = self.record_move.show(
                ui,
                s["session_id"].as_str(),
                rec,
                !self.ending && !run.stopping() && fresh,
            ) {
                run.send(json!({"command":"relocate_recording","edit":edit}));
            }
            if let Some(mark) = self.marks.show(
                ui,
                s["session_id"].as_str(),
                rec,
                !self.ending && !run.stopping(),
            ) {
                run.send(json!({"command":"mark_recording","mark":mark}));
            }
            if let Some(edit) = self.instant.show(
                ui,
                s["session_id"].as_str(),
                rec,
                !self.ending && !run.stopping(),
            ) {
                run.send(json!({"command":"instant_replay","edit":edit}));
            }
            dashboard::storage(ui, rec, status);
            if rec["can_redirect"] == true {
                ui.weak("原录像正在收尾。请选其他目录重新录制。");
            }
        }
        if !self.destinations.is_empty() && !self.ending {
            let available = [Canvas::Landscape, Canvas::Portrait].map(|c| self.has_canvas(c));
            self.record_live
                .show(ui, run, s, self.external, available, fresh);
        }
        let routes = watch::routes(s);
        let staged = s["publication"]["revision"].is_u64();
        if staged && !self.ending {
            self.publication
                .show(ui, s, &routes, &self.destinations, self.external, run);
        } else {
            self.publication.cancel();
        }
        self.planner.live(ui, capacity::Rates::snapshot(s));
        watch::continuity::show(ui, &routes);
        let selected = watch::links(ui, &routes);
        for row in routes {
            let number = row.number;
            let d = row.data;
            let orientation = if self.external {
                "原画幅"
            } else {
                self.destinations
                    .get(number.saturating_sub(1))
                    .map(|v| v.canvas.label())
                    .unwrap_or("")
            };
            let response = ui
                .push_id(("target", row.id), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(dest) = self.destinations.get(number.saturating_sub(1)) {
                            ui.strong(dest.platform.name());
                        }
                        dashboard::target(ui, d, number, orientation);
                        let disabled = d["enabled"] == false;
                        if staged {
                            if !self.ending && !disabled && ui.button("停止此路").clicked() {
                                self.publication.stop_one(s, row.id, run);
                            }
                        } else if ui
                            .button(if disabled {
                                "重新连接"
                            } else {
                                "停止此路"
                            })
                            .clicked()
                        {
                            run.send(
                                json!({"command":"set_enabled","id":row.id,"enabled":disabled}),
                            );
                        }
                        if !disabled
                            && d["state"] == "retrying"
                            && let Some(expected) = dashboard::retry_button(
                                ui,
                                d["retry_ticket"].as_u64(),
                                d["retry_in_ms"].as_u64(),
                                !self.ending,
                            )
                        {
                            run.send(
                                json!({"command":"retry_output","id":row.id,"expected":expected}),
                            );
                        }
                    });
                    let current = d["reconnect_for"]
                        .as_i64()
                        .filter(|n| d["connection"] == *n && d["enabled"] == true && d["state"] == "sending");
                    if let Some(connection) = self.reconnect.show(
                        ui,
                        s["session_id"].as_str(),
                        row.id,
                        number,
                        current,
                        fresh && !self.ending && !run.stopping() && s["source"] == "publishing",
                    ) {
                        run.send(json!({"command":"reconnect_output","id":row.id,"connection":connection}));
                    }
                    #[cfg(any(windows, target_os = "macos"))]
                    if let Some(session) = s["session_id"].as_str()
                        && let Some(check) = self.observations.show(
                            ui,
                            session,
                            row.id,
                            row.connection,
                            row.observations.iter(),
                        )
                    {
                        run.send(json!({"command":"viewer_check","check":check}));
                    }
                })
                .response;
            if selected == Some(number) {
                response.scroll_to_me(Some(egui::Align::Center));
            }
        }
    }
    fn live(
        &mut self,
        ui: &mut egui::Ui,
        status: &worker::State,
        editor: &mut Editor,
        allow_take: bool,
    ) {
        let s = &status.snapshot;
        let Some(run) = &self.active else { return };
        if let (Some(session), Some(timer)) = (s["session_id"].as_str(), end_timer::status(s))
            && let Some(edit) = self
                .timer
                .live(ui, session, timer, status.age(), !self.ending)
        {
            run.send(json!({"command":"set_end_timer","edit":edit}));
        }
        if let Some(edit) = self.record_timer.recording(
            ui,
            s["session_id"].as_str(),
            &s["recording"],
            status.age(),
            !self.ending && !run.stopping(),
        ) {
            run.send(json!({"command":"set_recording_timer","edit":edit}));
        }
        if self.external {
            external::show(ui, s, run);
            if s["source"] == "publishing" {
                self.chat.show(ui, s, run, None);
            }
            self.outputs(ui, s, !status.stale());
            return;
        }
        if s["source"] != "publishing" {
            self.viewer = Default::default();
            ui.label("正在检查并准备节目…");
            return;
        }
        let scene = &s["scene"];
        let version = scene["version"].as_u64();
        let permit = backup::can_resume(s);
        if self.resume != permit || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.resume = None;
        }
        backup::status(ui, s);
        let gate = &s["standby"];
        if gate["replace_supported"] == true
            && gate["active"] == true
            && gate["pending"] == false
            && gate["loading_backup"] != true
            && !self.ending
            && let (Some(session), Some(rev)) =
                (s["session_id"].as_str(), gate["revision"].as_u64())
            && let Some(cmd) = self
                .replacement
                .show(ui, session, rev, || Some(editor.saved_scenes()))
        {
            self.resume = None;
            run.send(cmd);
        }
        ui.horizontal_wrapped(|ui|{
            ui.strong(format!("正在输出 · {}",scene["name"].as_str().unwrap_or("场景")));
            if let Some(rev)=s["standby"]["revision"].as_u64(){
                if s["standby"]["pending"]==true{ui.label("备用切换中…");}
                else if s["standby"]["active"]==true{
                    if let Some(key)=permit{
                    if self.resume==Some(key){
                        if ui.button("确认恢复画面和声音").clicked(){
                            run.send(json!({"command":"set_standby","expected":rev,"active":false,"scene_version":version}));
                            self.resume=None;
                        }
                        if ui.button("取消恢复").clicked(){self.resume=None;}
                    }else if ui.button("退出静音备用…").clicked(){self.resume=Some(key);}
                    }else{ui.add_enabled(false,egui::Button::new("退出静音备用…"));}
                }else if ui.button("紧急遮挡并静音  F6").clicked() && let Some(cmd)=cover_command(s){
                    #[cfg(any(windows,target_os="macos"))]
                    self.viewer.player.stop();
                    run.send(cmd);
                }
            }
            if let Some(v)=s["mix"]["version"].as_u64(){
                if let Ok(mix)=editor.studio_mix() {
                    let mut levels=mix.levels;
                    let supported=s["mix"]["custom_ducking"]==true;
                    let compatible=(supported || levels.ducking.is_default() || !levels.duck_background)
                        && crate::compression::compatible(&s["mix"],levels.effects);
                    if ui.add_enabled(compatible,egui::Button::new("应用调音台参数"))
                        .on_disabled_hover_text("当前媒体进程不支持所选的人声均衡、人声压缩或自定义讲话压低，请先关闭不支持的设置。")
                        .clicked(){
                        if !supported {levels.ducking=Default::default();}
                        run.send(json!({"command":"set_levels","expected":v,"levels":levels}));
                    }
                }
                if ui.button("断开播出音频输入").clicked(){run.send(json!({"command":"disconnect_audio_inputs"}));}
            }
        });
        let mute_gate =
            (gate["active"] == false && gate["pending"] == false && gate["fallback"] != true)
                .then(|| gate["revision"].as_u64())
                .flatten();
        if let Some(session) = s["session_id"].as_str()
            && let Some(edit) = self.mix_memory.show(
                ui,
                session,
                &s["mix"],
                mute_gate,
                !self.ending && !run.stopping() && !status.stale() && s["source"] == "publishing",
            )
        {
            run.send(json!({"command":"mix_memory","edit":edit}));
        }
        if let Some(session) = s["session_id"].as_str()
            && let Some(edit) = self.input_mute.show(
                ui,
                session,
                &s["mix"],
                mute_gate,
                !self.ending && !run.stopping(),
                true,
            )
        {
            match edit {
                orange_program::mix::input_mute::Edit::Mute { input } => run.mute_input(input),
                _ => run.send(json!({"command":"input_mute","edit":edit})),
            }
        }
        let available = [Canvas::Landscape, Canvas::Portrait].map(|c| self.has_canvas(c));
        self.viewer.show(ui, s, run, editor, available);
        if let Some(edit) = self.curtain.show(
            ui,
            s["session_id"].as_str(),
            scene,
            mute_gate,
            !self.ending && !run.stopping() && !status.stale(),
            self.viewer.mask_picture(s),
        ) {
            run.send(json!({"command":"capture_cover","edit":edit}));
        }
        if let Some(cmd) = self.ducking.show(ui, s, !self.ending && !run.stopping()) {
            run.send(cmd);
        }
        if let Some(cmd) =
            self.compression
                .show(ui, s, !self.ending && !run.stopping() && !status.stale())
        {
            run.send(cmd);
        }
        if let Some(edit) = self
            .scene_timers
            .show(ui, s, !self.ending && !run.stopping())
        {
            run.send(json!({"command":"scene_timer","edit":edit}));
        }
        let standby = &s["standby"];
        let text_gate = (standby["active"] == false && standby["pending"] == false)
            .then(|| standby["revision"].as_u64())
            .flatten();
        let role = text_gate
            .zip(s["handoff"]["revision"].as_u64())
            .filter(|_| s["handoff"]["pending"] == false && s["handoff"]["human"] == false);
        if let Some(edit) = self.backup_voice.show(
            ui,
            s["session_id"].as_str(),
            serde_json::from_value(s["backup_voice"].clone()).ok(),
            role,
            !self.ending && !run.stopping(),
        ) {
            run.send(json!({"command":"backup_voice","edit":edit}));
        }
        if let Some(edit) = self.captions.show(
            ui,
            s["session_id"].as_str(),
            serde_json::from_value(s["live_captions"].clone()).ok(),
            !self.ending && !run.stopping(),
        ) {
            run.send(json!({"command":"live_captions","edit":edit}));
        }
        gestures::script(ui, serde_json::from_value(s["gesture_cue"].clone()).ok());
        if let Some(session) = s["session_id"].as_str()
            && let Ok(gesture) = serde_json::from_value(s["gesture"].clone())
            && let Some(edit) = gestures::show(
                ui,
                session,
                gesture,
                !self.ending
                    && !run.stopping()
                    && text_gate.is_some()
                    && s["handoff"]["human"] != true
                    && s["handoff"]["pending"] != true,
            )
        {
            run.send(json!({"command":"presenter_gesture","edit":edit,
                "host_revision":s["handoff"]["revision"].as_u64().unwrap_or_default()}));
        }
        if let Some(command) = self.media_desk.show(
            ui,
            s["session_id"].as_str(),
            &s["scene"],
            text_gate,
            !self.ending && !run.stopping(),
        ) {
            run.send(command.message());
        }
        if let Some(edit) = self.media_fade.show(
            ui,
            s["session_id"].as_str(),
            &s["media_fade"],
            &s["scene"]["playlist"],
            text_gate,
            !self.ending && !run.stopping(),
        ) {
            run.send(json!({"command":"media_fade","edit":edit}));
        }
        if let Some(edit) = self.layer_mix.show(
            ui,
            s["session_id"].as_str(),
            &s["scene"],
            text_gate,
            !self.ending && !run.stopping(),
        ) {
            run.send(json!({"command":"layer_mix","edit":edit}));
        }
        if let Some(edit) = self.placement.show(
            ui,
            s["session_id"].as_str(),
            &s["scene"],
            text_gate,
            !self.ending && !run.stopping(),
        ) {
            run.send(edit.command());
        }
        if let Some(edit) = self.scene_text.show(
            ui,
            s["session_id"].as_str(),
            &s["scene"],
            text_gate,
            !self.ending && !run.stopping(),
        ) {
            run.send(json!({"command":"scene_text","edit":edit}));
        }
        if let Some(edit) = self.slides.controls(
            ui,
            s["session_id"].as_str(),
            &s["scene"],
            text_gate,
            !self.ending && !run.stopping(),
        ) {
            run.send(json!({"command":"slideshow","edit":edit}));
        }
        // A reattached session does not inherit this editor's product notes.
        let materials = if self.background.attached {
            &[][..]
        } else {
            self.host.studio_materials()
        };
        editor
            .poll_collection()
            .0
            .sync_cards(if self.background.attached {
                &[]
            } else {
                self.card_deck.saved_cards()
            });
        self.chat.graphics(ui, s, run, materials, editor);
        let card_resolution =
            serde_json::from_value(s["programme"]["profile"]["resolution"].clone())
                .unwrap_or(self.profile.resolution);
        self.card_deck.show(
            ui,
            card_resolution,
            materials,
            Some((run, s)),
            self.chat.editing_card(),
        );
        crate::relay::transitions::progress(ui, &scene["transition"]);
        mix_memory::take::status(ui, scene);
        let mut linked = std::mem::take(&mut self.mix_take);
        let list_enabled = !self.ending
            && !self.automatic.reviewing()
            && status.loading_slot.is_none()
            && s["standby"]["pending"] == false;
        let actual_profile =
            serde_json::from_value::<Profile>(s["programme"]["profile"].clone()).ok();
        let previewing = self.transition_preview.show(
            ui,
            editor,
            actual_profile.as_ref().unwrap_or(&self.profile),
            &mut self.transition,
            &mut self.playlist,
            list_enabled && scene["playlist"]["active"] != true,
        );
        let recalling = editor.recent_scenes(
            ui,
            s["session_id"].as_str(),
            scene,
            list_enabled
                && !run.stopping()
                && !status.stale()
                && !previewing
                && !self.chat.editing_card()
                && !self.card_deck.reviewing(),
        );
        let ready = editor.ready();
        let compatible = !ready.is_some_and(|scene| {
            scene
                .host()
                .is_some_and(|key| s["host"]["digest"].as_str() != Some(key))
        });
        let enabled = scene["pending"] != true
            && s["standby"]["pending"] != true
            && !self.ending
            && compatible;
        let mut commands = preload::Control::Studio(run);
        if self.playlist.show(
            ui,
            editor,
            Some((run, s)),
            list_enabled,
            self.card_deck.saved_cards(),
        ) || self.automatic.active(ui, &mut commands, s, !self.ending)
        {
            self.preload = Default::default();
        } else {
            let take = self.preload.show(
                ui,
                &mut commands,
                s,
                status.loading_slot.as_deref(),
                ready,
                enabled,
            );
            if !matches!(take, preload::Take::Loaded(_)) || !enabled {
                self.automatic.clear();
            }
            if !compatible {
                ui.label("当前节目未预载此形象");
            } else if let (Some(ready), Some(_)) = (ready, version) {
                let manual = enabled
                    && !matches!(take, preload::Take::Disabled)
                    && !self.automatic.reviewing();
                let clear = !recalling
                    && !previewing
                    && !self.chat.editing_card()
                    && !self.card_deck.reviewing();
                let decision = linked.controls(
                    ui,
                    s,
                    ready,
                    &take,
                    &mut self.transition,
                    mix_memory::take::Controls {
                        manual,
                        supported: true,
                        label: "切到预览",
                        allow_key: allow_take && clear && !editor.browsing(ui.ctx()),
                        allow_mix: clear && !run.stopping() && !status.stale(),
                    },
                );
                self.mix_take = linked;
                if let Some(cmd) = decision.command {
                    run.send(cmd);
                } else if enabled
                    && !status.stale()
                    && !run.stopping()
                    && clear
                    && !decision.occupied
                    && s["standby"]["active"] == false
                    && let preload::Take::Loaded(id) = take
                {
                    self.automatic.schedule(
                        ui,
                        &mut commands,
                        s,
                        ready,
                        &id,
                        self.transition.selected(),
                    );
                }
            }
        }
        ui.separator();
        dashboard::encoders(ui, &s["programme"]);
        dashboard::sound(ui, s);
        if let Some(id) = s["session_id"].as_str()
            && let Some(request) =
                self.inputs
                    .show(ui, id, &s["mix"], Some(editor.device_choices()))
        {
            run.send(request.command());
        }
        if self.host.enabled && s["handoff"].is_object() {
            self.speaker.show(
                ui,
                run,
                s,
                self.background
                    .review
                    .unwrap_or_else(|| self.host.review_required()),
                &self.chat,
            );
        }
        #[cfg(any(windows, target_os = "macos"))]
        self.viewer.player.question(self.speaker.monitoring_pause());
        self.chat
            .show(ui, s, run, self.host.enabled.then_some(&self.speaker));
        self.outputs(ui, s, !status.stale());
        ui.weak("预览修改需手动切入。预览解绑不会停止已播出的来源。更换音频设备请先在调音台预览，再确认接入本场。平台观看状态需另行核对。");
    }
}

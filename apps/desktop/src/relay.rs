use crate::room::{Room, RoomStore};
use eframe::egui;
use orange_program::signal::TestPattern;
use orange_program::{canvas::Canvas, monitor_feed::Tap};
use orange_sessions::Launch;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
#[cfg(test)]
mod backup_tests;
#[cfg(test)]
mod caption_tests;
mod comments;
mod handoff;
#[cfg(test)]
mod live_tests;
mod mixer;
pub(crate) mod multiview;
mod pattern;
mod playlist;
mod preflight;
mod recording;
pub(crate) mod scenes;
mod standby;
mod switching;
pub(crate) mod transitions;
mod video;
mod voice;
use orange_program::mix::{Levels, Mix};
use orange_program::recording::Recording;
use orange_program::scene::Scene;
use orange_program::scene::transition::Transition;

#[derive(Default, Clone, Deserialize, serde::Serialize)]
struct Target {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trust_anchor: Option<orange_credentials::rtmps::TrustAnchor>,
    #[serde(default)]
    platform: Platform,
    #[serde(skip)]
    combined: String,
    #[serde(default)]
    canvas: Canvas,
    server: String,
    key: String,
}
#[cfg(test)]
use crate::publish_target::split_publish_url;
use orange_program::output::Platform;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Scene,
    External,
    Actor,
    Pattern,
}

enum StartSource {
    Scene(Scene, Option<Box<NativeStart>>),
    External,
    Actor(Box<NativeStart>),
    Pattern(TestPattern),
}

enum Action {
    Gesture(orange_program::gesture::Edit),
    BackupVoice(orange_program::backup_voice::Edit),
    LiveCaptions(orange_program::captions::live::Edit),
    EndTimer(orange_program::end_timer::Edit),
    RecordingTimer(orange_program::end_timer::RecordingEdit),
    LayerMix(orange_program::scene::live_layers::Edit),
    PlaceLayers(crate::production::scene_levels::placement::Command),
    SilenceWatch(orange_program::mix::silence::Edit),
    PictureWatch(orange_program::video::watch::Edit),
    MixMemory(orange_program::mix::memory::Edit),
    InputMute(orange_program::mix::input_mute::Edit),
    MediaFade(orange_program::mix::media_fade::Edit),
    Slideshow(orange_program::scene::slideshow::Edit),
    SceneText(orange_program::scene::live_text::Edit),
    CaptureCover(orange_program::scene::capture::curtain::Edit),
    SceneTimer(orange_program::scene::timer::live::Edit),
    Media(crate::production::media_desk::Command),
    DisconnectAudioInputs,
    SwitchInput(crate::production::inputs::Request),
    SetLevels(u64, Levels),
    ScheduleRecording(orange_program::end_timer::start::Edit),
    StartRecording(Recording, Option<u64>),
    PauseRecording(bool, Option<u64>),
    KeepRecordingPart(orange_program::recording::retention::Keep),
    SplitRecording(orange_program::recording::split::Request),
    RelocateRecording(orange_program::recording::split::Relocate),
    StopRecording(Option<u64>),
    MarkRecording(orange_sessions::marks::Request),
    InstantReplay(orange_sessions::clips::Request),
    TakeScene(u64, Scene, Transition),
    ViewerCheck(orange_program::viewing::Check),
    Review(u64, Option<String>),
    Script(String, u64, Value),
    Ask(String, Value),
    DialogueContext(Value),
    Material(Value),
    Inspect(Canvas, bool, Option<Tap>),
    Start(
        Vec<(String, Target)>,
        StartSource,
        Launch,
        Option<Recording>,
        Option<Box<Mix>>,
        Box<preflight::Task>,
    ),
    Toggle(String, bool),
    RetryOutput(String, u64),
    ReconnectOutput(String, i64),
    Speak(String, String),
    Interrupt,
    Stop,
}
#[derive(serde::Serialize)]
struct NativeStart {
    rundown: orange_program::rundown::Rundown,
    name: String,
    asset: orange_avatar::Asset,
    opening: String,
}

#[derive(Deserialize)]
struct Output {
    #[serde(default)]
    loopback: Option<bool>,
    #[serde(default)]
    quality: Value,
    #[serde(default)]
    progress_age_ms: Option<u64>,
    #[serde(default)]
    tracks: Option<orange_program::viewing::Tracks>,
    #[serde(default)]
    media_runs: Option<orange_program::viewing::MediaRuns>,
    #[serde(default)]
    retry_ticket: Option<u64>,
    #[serde(default)]
    reconnect_for: Option<i64>,
    #[serde(default)]
    retry_in_ms: Option<u64>,
    #[serde(default)]
    connection: i64,
    #[serde(default)]
    viewing: Vec<orange_program::viewing::Observation>,
    #[serde(default)]
    transport: String,
    error_kind: Option<String>,
    #[serde(default)]
    platform: Platform,
    canvas: Option<Canvas>,
    destination: String,
    enabled: bool,
    state: String,
    media_bytes: u64,
}

impl Output {
    fn current(&self, elapsed: u64) -> Option<i64> {
        orange_program::viewing::current_connection(
            self.enabled,
            &self.state,
            self.connection,
            self.progress_age_ms.map(|v| v.saturating_add(elapsed)),
        )
    }
}

#[derive(Deserialize)]
struct Snapshot {
    #[serde(default)]
    backup_voice: Option<orange_program::backup_voice::Status>,
    #[serde(default)]
    live_captions: Option<orange_program::captions::live::Status>,
    #[serde(default)]
    gesture: Option<orange_program::gesture::Status>,
    #[serde(default)]
    gesture_cue: Option<orange_program::gesture::script::Receipt>,
    #[serde(default)]
    end_timer: Option<orange_program::end_timer::Status>,
    #[serde(default)]
    ingest: Value,
    #[serde(default)]
    resources: Option<orange_program::resources::Minute>,
    #[serde(skip, default = "Instant::now")]
    received: Instant,
    #[serde(default)]
    standby: Option<standby::Status>,
    #[serde(default)]
    handoff: Option<handoff::Status>,
    #[serde(default)]
    host: Value,
    #[serde(default)]
    mix: Value,
    #[serde(default)]
    media_fade: Value,
    #[serde(default)]
    recording: Value,
    #[serde(default)]
    recording_windows: Option<orange_program::end_timer::start::Windows>,
    #[serde(default)]
    recording_start: Option<orange_program::end_timer::start::Status>,
    #[serde(default)]
    recording_canvas: Option<Canvas>,
    #[serde(default)]
    scene: Value,
    #[serde(default)]
    rundown: Value,
    #[serde(default)]
    history: Value,
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    preview: Option<Picture>,
    #[serde(default)]
    monitor_routes: u8,
    #[serde(default)]
    still_canvases: Vec<Canvas>,
    #[serde(default)]
    compare_canvas: Option<Canvas>,
    #[serde(default)]
    recording_preview: Value,
    source: String,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    programme: Value,
    #[serde(default)]
    cue: Value,
    #[serde(default)]
    dialogue_memory: Value,
    #[serde(default)]
    dictation_timing: Value,
    #[serde(default)]
    text_timing: Value,
    #[serde(default)]
    voice_input: Value,
    #[serde(default)]
    room_comments: Value,
    #[serde(default)]
    card: Value,
    #[serde(default)]
    manual_answer_version: Option<u64>,
    #[serde(default)]
    answer_sources_version: Option<u64>,
    #[serde(default)]
    material_qa: Value,
    source_error: Option<String>,
    destinations: Vec<Output>,
}
impl Snapshot {
    fn prompt_feed(&self) -> crate::production::prompter::Feed<'_> {
        crate::production::prompter::Feed::read(
            self.session_id.as_deref(),
            &self.scene,
            self.mode == "scene"
                && self.source == "publishing"
                && self.received.elapsed() <= Duration::from_secs(3)
                && self.standby.and_then(standby::Status::clock_gate).is_some(),
        )
    }
}
#[derive(Deserialize)]
struct Picture {
    #[serde(default)]
    captured_ms: u64,
    #[serde(default)]
    canvas: Canvas,
    sample_48k: u64,
    jpeg: String,
}

fn request(address: SocketAddr, token: &str, mut value: Value) -> io::Result<Option<Value>> {
    let mut socket = match TcpStream::connect_timeout(&address, Duration::from_millis(500)) {
        Ok(socket) => socket,
        // Winsock can retry a refused loopback connection beyond our short poll timeout.
        // A live worker still owns both listener ports, preventing a second sender on a race.
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::ConnectionRefused | io::ErrorKind::TimedOut
            ) =>
        {
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    let scene_request = matches!(
        value["command"].as_str(),
        Some(
            "take_scene"
                | "replace_backup"
                | "start_playlist"
                | "arm_scene"
                | "preload_scene"
                | "backup_voice"
        )
    );
    socket.set_read_timeout(Some(Duration::from_secs(if scene_request {
        16
    } else if value["command"] == "show_card" && value["edit"]["read_aloud"].is_array() {
        4
    } else {
        2
    })))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    value["token"] = token.into();
    if scene_request {
        // A single write avoids per-field round trips on large scene graphs.
        let mut bytes = serde_json::to_vec(&value).map_err(io::Error::other)?;
        bytes.push(b'\n');
        let limit = if value["command"] == "start_playlist" {
            orange_program::scene::playlist::MAX_COMMAND
        } else if value["command"] == "backup_voice" {
            orange_program::backup_voice::MAX_COMMAND as u64
        } else {
            64 * 1024
        };
        if bytes.len() as u64 > limit {
            return Err(io::Error::other("场景或轮播内容过大，请精简后重试。"));
        }
        socket.write_all(&bytes)?;
    } else {
        writeln!(socket, "{value}")?;
    }
    let mut reply = String::new();
    BufReader::new(socket.take(256 * 1024)).read_line(&mut reply)?;
    let reply: Value =
        serde_json::from_str(&reply).map_err(|_| io::Error::other("无法验证媒体进程响应"))?;
    if let Some(error) = reply["error"].as_str() {
        return Err(io::Error::other(match error {
            "protected source missing" => "受保护的来源仍未恢复，请检查画面或切换到可用场景",
            "invalid standby scene" => "备用素材不可用，原备用画面保持不变",
            "standby unavailable" => "当前节目不支持备用画面",
            "standby changed" | "standby pending" => "备用画面状态已改变，请核对本场输出后重试",
            "standby scene changed" => "场景已变化或正在切换，请重新核对恢复目标",
            "on standby" => "备用画面期间暂停主持操作",
            "human in control" => "当前由真人接管，角色播报已停用",
            "handoff changed" => "主持状态已改变，请核对本场最新状态",
            "handoff pending" => "主持交接尚未生效，请稍候",
            "material question changed" | "invalid answer sources" => {
                "资料问答或主持状态已变化，请核对已审资料和当前节目。"
            }
            "no live presenter" => "本场没有可交接的角色",
            "programme changed" => "节目播放位置已改变，请查看当前段后重试",
            "stale session" => "当前场次已更换，请刷新中控后重试",
            "retry changed" => "这次重试等待已结束，请核对当前连接",
            "reconnect changed" => "本路连接已变化，请刷新后重新确认",
            "scene changed" => "其他操作已切换场景，请核对播出画面后重试",
            "scene change pending" => "上一场景正在切换，请稍候",
            "recording changed" => "本场已经开始新一次录制，旧指令未执行，请核对录制状态",
            "recording busy" => "上一次录像尚未结束，请稍候再试",
            "replay changed" => "回放缓存已变化，请核对时长后重试",
            "replay busy" => "正在另存上一段回放，请稍后再试",
            "replay not ready" => "还没有可保存的回放，请等待新的画面和声音",
            "replay writer unavailable" => "无法启动回放写入，请稍后重试",
            "recording mark expired" => "录像画面时间已变化，请刷新后重新标记",
            "recording part unavailable" | "invalid recording part" => {
                "该分段已保留或已进入清理，请刷新录像列表"
            }
            "recording directory unavailable" => "续录目录不可用，请检查正在收尾的录像和新目录。",
            "recording split changed" | "recording split unavailable" => {
                "分段状态已变化，请核对当前录像文件"
            }
            "recording inactive" => "录像状态已改变，请重新核对",
            "recording segment changed" | "recording mark changed" => {
                "录像分段或标记已变化，请核对后重试"
            }
            "invalid recording mark" => "请检查标记备注和本场标记数量",
            "recording history unavailable" => "本场历史记录不可用或繁忙，标记未保存",
            "audio input already active" => "该音频设备已经接入本场",
            "monitor active" => "请先停止节目监听再更换系统声音",
            "audio input unavailable" | "invalid audio input" => "新音频设备不可用，请重新选择",
            "mix changed" => "节目混音已被其他窗口修改，请核对后重试",
            "invalid recording window" => "录制时段无效或已过，请重新选择起止时间",
            "recording start changed" | "recording start unavailable" => {
                "开录安排已变化或不可用，请核对最新状态"
            }
            "recording timer changed" | "recording timer unavailable" => {
                "停录定时已变化或不可用，请核对录像状态"
            }
            "end timer changed" => "定时结束设置已变化或已到时，请核对本场",
            "本场未绑定虚拟形象" => "本场未绑定虚拟形象，请在开播前准备角色场景",
            "场景与本场角色版本不同" => "本场角色版本已固定，请使用同一版本的角色",
            "角色预加载失败，请检查素材和渲染进程" => {
                "角色预加载失败，原节目继续播出"
            }
            "invalid scene text" => "无法生成新文字，请检查字数、行数和字体支持",
            "scene text changed" | "scene text unavailable" => {
                "播出文字或场景已变化，请核对节目监看后重试"
            }
            "invalid media fade" | "media fade changed" | "media fade unavailable" => {
                "素材音量或备用状态已变化，请核对后重试"
            }
            "invalid layer mix" | "layer mix changed" | "layer mix unavailable" => {
                "现场图层已变化或不可调整，请重新核对"
            }
            "slideshow changed" | "slideshow unavailable" => "图片轮播状态已变化，请核对后重试",
            "scene timer changed" | "scene timer unavailable" => {
                "画面计时器已变化或不可用，请核对后重试"
            }
            "backup changed" | "backup unavailable" => "备用录音或播报状态已改变，请核对本场设置",
            "invalid backup audio" | "backup approval required" => "录音无效或未确认，请重新选择",
            "caption layout changed" | "caption layout unavailable" => {
                "本场字幕设置已变化或不可用，请刷新后核对"
            }
            "presenter gesture changed" | "presenter gesture unavailable" => {
                "形象或动作已改变，请核对当前播出状态"
            }
            "question input busy" => "正在保护语音提问，请等待转写完成。",
            "silence watch changed" | "silence watch unavailable" | "invalid silence watch" => {
                "无声提醒状态已变化，请核对最新电平后重试"
            }
            "picture watch changed" | "picture watch unavailable" | "invalid picture watch" => {
                "画面提醒状态已变化，请核对最新画面后重试"
            }
            "input mute changed" | "input mute unavailable" => {
                "节目输入或静音状态已变化，请重新核对。"
            }
            "preparation changed" => "本次预备已结束或已切换，未影响新的提问。",
            "dialogue context changed" => "问答记忆已变化，请在本轮结束后核对参考范围。",
            "dictation expired" | "dictation changed" => {
                "语音提问已超时或主持状态变化，请重新提问。"
            }
            "preload changed" | "invalid preload" => "预载已过期或与预览不匹配，请取消后重新预载。",
            "automatic take active" => "请先取消当前自动切场安排。",
            "automatic take unavailable" | "automatic take changed" => {
                "切场条件或节目状态已改变，请重新核对预览。"
            }
            "playlist active" => "请先停止场景轮播再手动切场。",
            "playlist changed" | "playlist unavailable" => {
                "轮播已变化或本场暂不可用，请核对轮播状态。"
            }
            "invalid playlist" | "invalid playlist card" => {
                "请检查场景、转场、停留时间和随场卡片。"
            }
            "playlist narration unavailable" | "invalid narration" => {
                "随场朗读不可用，请核对角色和声音设置。"
            }
            "card changed" | "card unavailable" => "场景或信息卡已变化，请重新预览。",
            "card source changed" => "评论对应线路已变化，请重新选择。",
            "invalid card" => "信息卡内容或时长不符合要求。",
            "media cue retiring" => "上一次素材定位仍在关闭，请稍后再试",
            "media cue changed" | "media cue unavailable" => "定位或播出素材已改变，请重新核对",
            "media changed" => "媒体播放状态已变化，请刷新后重试",
            "clean encoder failed" => "净版编码器不可用，请结束本场后检查录像设置",
            "recording view changed" => "本场录像方式与画幅已固定，请核对录像设置",
            "recording canvas unavailable" => "当前场次未生成该画幅，请重新选择",
            _ if scene_request => "场景未切换，请检查采集来源、音视频、图片和字体后重试",
            _ => "媒体进程拒绝操作",
        }));
    }
    Ok(Some(reply))
}

struct Manager {
    executable: std::path::PathBuf,
    input: SocketAddr,
    address: SocketAddr,
    token: String,
    ingest_key: String,
}

impl Manager {
    fn inspect(&self) -> io::Result<Option<Snapshot>> {
        self.preview(Canvas::default(), true, None)
    }
    fn preview(
        &self,
        canvas: Canvas,
        want_picture: bool,
        compare: Option<(Tap, String)>,
    ) -> io::Result<Option<Snapshot>> {
        let mut cmd = json!({"command":"snapshot","preview":want_picture});
        if let Some((tap, session)) = compare {
            cmd["compare"] = json!(tap);
            cmd["session_id"] = json!(session);
        }
        if canvas == Canvas::Portrait || cmd.get("compare").is_some() {
            cmd["canvas"] = json!(canvas);
        }
        request(self.address, &self.token, cmd)?
            .map(serde_json::from_value)
            .transpose()
            .map_err(io::Error::other)
    }

    fn start(
        &self,
        targets: Vec<(String, Target)>,
        source: StartSource,
        session: Option<Launch>,
        recording: Option<Recording>,
        mix: Option<Mix>,
        check: Option<preflight::Task>,
    ) -> io::Result<Option<Snapshot>> {
        if !check.as_ref().is_some_and(|c| c.check_only)
            && let Some(active) = self.inspect()?
        {
            return Ok(Some(active));
        }
        let generated = !matches!(source, StartSource::External);
        let (native, pattern, scene, scene_host) = match source {
            StartSource::External => (None, None, None, None),
            StartSource::Actor(actor) => (Some(actor), None, None, None),
            StartSource::Pattern(pattern) => (None, Some(pattern), None, None),
            StartSource::Scene(scene, host) => (None, None, Some(scene), host),
        };
        let dest: Vec<_> = targets
            .into_iter()
            .map(|(id, target)| json!({"id":id,"server":target.server,"stream_key":target.key,"platform":target.platform,"trust_anchor":target.trust_anchor,"canvas":generated.then_some(target.canvas)}))
            .collect();
        let mut config = json!({"listen":self.input,"app":"live","stream_key":self.ingest_key,"native":native,"session":session,
            "control_listen":self.address,"control_token":self.token,"destinations":dest});
        if let Some(recording) = recording {
            config["recording"] = json!(recording);
        }
        if let Some(seconds) = check.as_ref().and_then(|c| c.end_after_secs) {
            config["end_after_secs"] = seconds.into();
        }
        if generated && let Some(request) = &check {
            config["standby"] = json!(request.standby);
            if let Some(backup) = &request.local_backup {
                config["local_backup"] = json!(backup);
            }
            if request.video != Default::default() {
                config["video"] = json!(request.video);
            }
        }
        if let Some(mix) = mix {
            config["mix"] = json!(mix);
        }
        if let Some(pattern) = pattern {
            config["test_pattern"] = json!(pattern);
        }
        if let Some(scene) = scene {
            if let Some(host) = scene_host {
                config["scene_host"] = json!(host);
            }
            if let Some(request) = &check {
                crate::production::opening::apply(&mut config, &request.opening_inputs);
            }
            config["captures"] = json!(scene.bindings());
            config["scene"] = json!(scene);
        }
        let payload = serde_json::to_vec(&config)?;
        if payload.len() + 1 > 256 * 1024 {
            return Err(io::Error::other(
                "开播配置超过 256 KiB，请减少节目内容或资料数量",
            ));
        }
        if let Some(check) = check {
            let report = preflight::run(&self.executable, &payload)?;
            let failure =
                (!report.ready()).then(|| report.failure().unwrap_or("本机检查未完成").to_owned());
            let _ = check.result.send(report);
            if check.check_only {
                return Ok(None);
            }
            if let Some(reason) = failure {
                return Err(io::Error::other(reason));
            }
            if let Some(active) = self.inspect()? {
                return Ok(Some(active));
            }
        }
        let mut child = Command::new(&self.executable)
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let started = (|| {
            if let Some(mut pipe) = child.stdin.take() {
                pipe.write_all(&payload)?;
                pipe.write_all(b"\n")?;
            }
            let end = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(active) = self.inspect()? {
                    return Ok(Some(active));
                }
                if child.try_wait()?.is_some() {
                    let mut details = String::new();
                    if let Some(pipe) = child.stderr.take() {
                        let _ = pipe.take(4096).read_to_string(&mut details);
                    }
                    if details.contains("推流目标已被") {
                        return Err(io::Error::other(
                            "目的地已被另一场直播占用，或目标登记失败。请检查场次记录。",
                        ));
                    }
                    return Err(io::Error::other(
                        "媒体进程未启动，请检查地址格式、重复目标或端口占用",
                    ));
                }
                if Instant::now() >= end {
                    return Err(io::Error::other("等待媒体进程超时"));
                }
                std::thread::sleep(Duration::from_millis(80));
            }
        })();
        if started.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        started
    }

    fn execute(
        &self,
        action: Action,
        expected: Option<(String, u64)>,
    ) -> io::Result<Option<Snapshot>> {
        let stopping = matches!(action, Action::Stop);
        let host_command = matches!(
            action,
            Action::Gesture(..)
                | Action::Speak(..)
                | Action::Ask(..)
                | Action::Material(_)
                | Action::DialogueContext(_)
                | Action::Interrupt
                | Action::Review(..)
                | Action::Script(..)
        );
        let recording_run = match &action {
            Action::StartRecording(_, run)
            | Action::PauseRecording(_, run)
            | Action::StopRecording(run) => *run,
            _ => None,
        };
        let mut message = match action {
            Action::BackupVoice(edit) => json!({"command":"backup_voice","edit":edit}),
            Action::LiveCaptions(edit) => json!({"command":"live_captions","edit":edit}),
            Action::Gesture(edit) => json!({"command":"presenter_gesture","edit":edit}),
            Action::LayerMix(edit) => json!({"command":"layer_mix","edit":edit}),
            Action::PlaceLayers(edit) => edit.command(),
            Action::SilenceWatch(edit) => json!({"command":"silence_watch","edit":edit}),
            Action::PictureWatch(edit) => json!({"command":"picture_watch","edit":edit}),
            Action::MixMemory(edit) => json!({"command":"mix_memory","edit":edit}),
            Action::InputMute(edit) => json!({"command":"input_mute","edit":edit}),
            Action::MediaFade(edit) => json!({"command":"media_fade","edit":edit}),
            Action::Slideshow(edit) => json!({"command":"slideshow","edit":edit}),
            Action::SceneText(edit) => json!({"command":"scene_text","edit":edit}),
            Action::CaptureCover(edit) => json!({"command":"capture_cover","edit":edit}),
            Action::SceneTimer(edit) => json!({"command":"scene_timer","edit":edit}),
            Action::Media(command) => command.message(),
            Action::SwitchInput(request) => request.command(),
            Action::DisconnectAudioInputs => json!({"command":"disconnect_audio_inputs"}),
            Action::SetLevels(expected, levels) => {
                json!({"command":"set_levels","expected":expected,"levels":levels})
            }
            Action::ScheduleRecording(edit) => json!({"command":"schedule_recording","edit":edit}),
            Action::StartRecording(spec, _) => {
                json!({"command":"start_recording","recording":spec})
            }
            Action::PauseRecording(paused, _) => {
                json!({"command":"pause_recording","paused":paused})
            }
            Action::StopRecording(_) => json!({"command":"stop_recording"}),
            Action::KeepRecordingPart(edit) => json!({"command":"keep_recording_part","edit":edit}),
            Action::SplitRecording(edit) => json!({"command":"split_recording","edit":edit}),
            Action::RelocateRecording(edit) => json!({"command":"relocate_recording","edit":edit}),
            Action::MarkRecording(mark) => json!({"command":"mark_recording","mark":mark}),
            Action::InstantReplay(edit) => json!({"command":"instant_replay","edit":edit}),
            Action::TakeScene(version, scene, transition) => {
                let mut request = json!({"command":"take_scene","expected":version,"scene":scene,"captures":scene.bindings()});
                if transition != Transition::default() {
                    request["transition"] = json!(transition);
                }
                request
            }
            Action::RecordingTimer(edit) => json!({"command":"set_recording_timer","edit":edit}),
            Action::EndTimer(edit) => json!({"command":"set_end_timer","edit":edit}),
            Action::ViewerCheck(check) => json!({"command":"viewer_check","check":check}),
            Action::Review(id, text) => json!({"command":"review","generation":id,"text":text}),
            Action::Script(id, revision, operation) => {
                json!({"command":"script","request_id":id,"revision":revision,"operation":operation})
            }
            Action::Inspect(canvas, picture, compare) => {
                return self.preview(canvas, picture, compare.zip(expected.map(|v| v.0)));
            }
            Action::Start(targets, source, spec, recording, mix, check) => {
                return self.start(
                    targets,
                    source,
                    Some(spec),
                    recording,
                    mix.map(|m| *m),
                    Some(*check),
                );
            }
            Action::Material(cmd) | Action::DialogueContext(cmd) => cmd,
            Action::Ask(id, mut cmd) => {
                cmd["command"] = "ask".into();
                cmd["request_id"] = id.into();
                cmd
            }
            Action::Speak(id, text) => json!({"command":"speak","request_id":id,"text":text}),
            Action::Interrupt => json!({"command":"interrupt"}),
            Action::Toggle(id, enabled) => {
                json!({"command":"set_enabled","id":id,"enabled":enabled})
            }
            Action::ReconnectOutput(id, connection) => {
                json!({"command":"reconnect_output","id":id,"connection":connection})
            }
            Action::RetryOutput(id, expected) => {
                json!({"command":"retry_output","id":id,"expected":expected})
            }
            Action::Stop => json!({"command":"shutdown"}),
        };
        if let Some(run) = recording_run {
            message["expected_run"] = run.into();
        }
        if let Some((session, revision)) = expected {
            message["session_id"] = session.into();
            if host_command && revision > 0 {
                message["host_revision"] = revision.into();
            }
        }
        let message_session = message["session_id"].as_str().map(str::to_owned);
        let reply = request(self.address, &self.token, message)?;
        if !stopping {
            return self.inspect();
        }
        if reply.is_none_or(|r| r["stopping"] != true) {
            return Err(io::Error::other("未收到结束确认，请核对当前场次"));
        }
        if let Some(id) = message_session {
            let until = Instant::now() + Duration::from_secs(6);
            let dir = orange_sessions::user_data().map_err(io::Error::other)?;
            loop {
                if let Some(reason) =
                    orange_sessions::end_reason(&dir, &id).map_err(io::Error::other)?
                {
                    return if matches!(
                        reason.as_str(),
                        "operator_stop" | "timer_stop" | "playlist_stop"
                    ) {
                        Ok(None)
                    } else {
                        Err(io::Error::other("本场异常结束，请检查场次记录与录像"))
                    };
                }
                if Instant::now() >= until {
                    return Err(io::Error::other(
                        "已请求停止，尚未确认收尾，请核对场次记录与最后一段录像",
                    ));
                }
                std::thread::sleep(Duration::from_millis(120));
            }
        }
        Ok(None)
    }
}

type Job = (Action, Option<(String, u64)>);

pub struct Relay {
    planner: crate::production::capacity::Planner,
    prompter: crate::production::prompter::Panel,
    timer: crate::production::end_timer::Panel,
    media_desk: crate::production::media_desk::Panel,
    layer_mix: crate::production::scene_levels::Panel,
    placement: crate::production::scene_levels::placement::Panel,
    media_fade: crate::production::media_fade::Panel,
    captions: crate::programme::captions::live::Panel,
    backup_voice: crate::production::backup_voice::Panel,
    slides: crate::production::slideshow::Panel,
    scene_text: crate::production::scene_text::Panel,
    curtain: crate::production::curtain::Panel,
    opening_inputs: crate::production::opening::Opening,
    scene_timers: crate::production::scene_timers::Panel,
    capture_scope: orange_capture::Scope,
    video: video::Panel,
    preflight: preflight::Panel,
    starting: bool,
    standby: standby::Panel,
    end: Option<standby::End>,
    closing: bool,
    handoff: handoff::Panel,
    connection_checks: crate::publish_target::check::Desk,
    reconnect: crate::production::dashboard::reconnect::Panel,
    auto_host: bool,
    mixer: mixer::Panel,
    recording: recording::Panel,
    listening: crate::listening::Panel,
    viewer: crate::viewing::Editor,
    preview_canvas: Canvas,
    compare: crate::production::monitor::Comparison,
    still: crate::production::monitor::still::Panel,
    review_id: Option<u64>,
    review_text: String,
    input: SocketAddr,
    inspecting: bool,
    mic: voice::Panel,
    comments: comments::Panel,
    card_deck: crate::production::card_deck::Panel,
    playlist: playlist::Desk,
    preview: Option<(u64, egui::TextureHandle)>,
    question: String,
    model: crate::production::host::RoomModel,
    source: Source,
    pattern: Option<pattern::Panel>,
    scenes: Option<scenes::Editor>,
    switching: switching::Desk,
    announce: String,
    inputs: [Target; 2],
    ingest_key: String,
    commands: mpsc::Sender<Job>,
    replies: mpsc::Receiver<io::Result<Option<Snapshot>>>,
    snapshot: Option<Snapshot>,
    busy: bool,
    last: Instant,
    error: String,
}

impl Relay {
    pub(crate) fn has_session(&self) -> bool {
        self.starting
            || self
                .snapshot
                .as_ref()
                .is_some_and(|s| s.session_id.is_some())
    }
    pub(crate) fn unsaved_cards(&self) -> bool {
        self.card_deck.dirty()
    }
    pub(crate) fn unsaved_playlist(&self) -> bool {
        self.playlist.list.dirty()
    }
    pub(crate) fn discard_drafts(&mut self) {
        self.card_deck.discard_edits();
        self.playlist.list.revert();
    }
    pub fn cancel_input(&mut self) {
        self.prompter.dismiss();
        self.switching.leave();
        self.card_deck.cancel_review();
        self.playlist.list.clear_review();
        self.comments.close();
        self.review_id = None;
        self.review_text.clear();
        if let Some(editor) = &mut self.scenes {
            editor.stop_preview();
        }
        self.mic.cancel();
        self.listening.stop();
    }
    pub fn open(
        store: &mut RoomStore,
        rehearsal_model: &str,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let [token, ingest_key] = store.relay_keys()?;
        let (input, address) = store.ports()?;
        let manager = Manager {
            executable: std::env::current_exe()?.with_file_name("orange-media-worker.exe"),
            input,
            address,
            token,
            ingest_key,
        };
        let (commands, jobs) = mpsc::channel();
        let (result, replies) = mpsc::channel();
        let inputs = match store.saved_destinations()? {
            Some(data) => serde_json::from_slice(&data)?,
            None => Default::default(),
        };
        let mut relay = Self::connected(&manager, inputs, rehearsal_model, commands, replies);
        relay.video.profile = store.video()?;
        relay.card_deck = crate::production::card_deck::Panel::windows_room(store);
        relay.playlist.list = crate::production::playlist::Panel::windows_room(store);
        relay.standby.slate = store.standby()?;
        std::thread::spawn(move || {
            for (action, session) in jobs {
                if result.send(manager.execute(action, session)).is_err() {
                    break;
                }
            }
        });
        relay.submit(Action::Inspect(Canvas::default(), true, None));
        Ok(relay)
    }

    fn connected(
        manager: &Manager,
        inputs: [Target; 2],
        rehearsal_model: &str,
        commands: mpsc::Sender<Job>,
        replies: mpsc::Receiver<io::Result<Option<Snapshot>>>,
    ) -> Self {
        Self {
            preflight: Default::default(),
            planner: Default::default(),
            prompter: Default::default(),
            timer: Default::default(),
            media_desk: crate::production::media_desk::Panel::expanded(),
            layer_mix: Default::default(),
            placement: Default::default(),
            media_fade: Default::default(),
            captions: Default::default(),
            backup_voice: Default::default(),
            slides: Default::default(),
            scene_text: Default::default(),
            curtain: Default::default(),
            opening_inputs: Default::default(),
            scene_timers: Default::default(),
            video: Default::default(),
            starting: false,
            capture_scope: orange_capture::Scope::new(&manager.token, manager.executable.clone()),
            standby: standby::Panel::new(manager.address, manager.token.clone()),
            end: None,
            closing: false,
            handoff: handoff::Panel::new(manager.address, manager.token.clone()),
            connection_checks: Default::default(),
            reconnect: Default::default(),
            auto_host: false,
            recording: Default::default(),
            mixer: Default::default(),
            listening: crate::listening::Panel::new(manager.address, manager.token.clone()),
            preview_canvas: Canvas::default(),
            compare: Default::default(),
            still: Default::default(),
            viewer: Default::default(),
            review_id: None,
            review_text: String::new(),
            input: manager.input,
            inspecting: false,
            mic: voice::Panel::new(manager),
            comments: comments::Panel::new(manager),
            card_deck: Default::default(),
            playlist: playlist::Desk::new(manager),
            preview: None,
            question: String::new(),
            model: crate::production::host::RoomModel::for_room(rehearsal_model),
            source: Source::Actor,
            pattern: None,
            scenes: None,
            switching: switching::Desk::new(manager),
            announce: String::new(),
            inputs,
            ingest_key: manager.ingest_key.clone(),
            commands,
            replies,
            snapshot: None,
            busy: false,
            last: Instant::now(),
            error: String::new(),
        }
    }

    fn submit(&mut self, action: Action) {
        self.starting = matches!(&action,Action::Start(..,check) if !check.check_only);
        self.closing = matches!(action, Action::Stop);
        self.inspecting = matches!(action, Action::Inspect(..));
        if !self.inspecting {
            self.error.clear();
        }
        let session = self
            .snapshot
            .as_ref()
            .and_then(|s| Some((s.session_id.clone()?, s.handoff.map_or(0, |h| h.revision))));
        self.busy = self.commands.send((action, session)).is_ok();
        if !self.busy {
            self.error = "后台控制线程已退出".into();
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut RoomStore,
        asset: &orange_avatar::Asset,
        actor_name: &str,
        room: &mut Room,
        settings: &mut crate::listening::Settings,
    ) {
        self.model.tick(ui.ctx());
        if let Ok(reply) = self.replies.try_recv() {
            self.busy = false;
            self.closing = false;
            self.last = Instant::now();
            match reply {
                Ok(snapshot) => {
                    if self.starting && snapshot.is_some() {
                        self.recording.started();
                        self.timer = Default::default();
                        self.auto_host = false;
                        self.pattern = None;
                        self.mixer.take();
                        self.preflight = Default::default();
                    }
                    if let Some(s) = &snapshot
                        && s.recording_canvas != Some(self.preview_canvas)
                        && !s
                            .destinations
                            .iter()
                            .any(|o| o.canvas == Some(self.preview_canvas))
                    {
                        self.preview_canvas = s
                            .destinations
                            .iter()
                            .find_map(|o| o.canvas)
                            .or(s.recording_canvas)
                            .unwrap_or_default();
                    }
                    if self.snapshot.as_ref().and_then(|s| s.session_id.as_ref())
                        != snapshot.as_ref().and_then(|s| s.session_id.as_ref())
                    {
                        self.preview = None;
                        self.compare = Default::default();
                    }
                    if let Some(pic) = snapshot.as_ref().and_then(|s| s.preview.as_ref()) {
                        if self.preview.as_ref().is_none_or(|(stamp, tex)| {
                            *stamp != pic.sample_48k
                                || tex.size()[0] != pic.canvas.size().0 as usize / 4
                        }) && let Some(color) = crate::viewing::thumbnail(&pic.jpeg, pic.canvas)
                        {
                            if let Some((stamp, tex)) = &mut self.preview {
                                *stamp = pic.sample_48k;
                                tex.set(color, egui::TextureOptions::LINEAR);
                            } else {
                                self.preview = Some((
                                    pic.sample_48k,
                                    ui.ctx().load_texture(
                                        "live-programme",
                                        color,
                                        egui::TextureOptions::LINEAR,
                                    ),
                                ));
                            }
                        }
                    } else {
                        self.preview = None;
                    }
                    if self.snapshot.as_ref().and_then(|s| s.session_id.as_ref())
                        != snapshot.as_ref().and_then(|s| s.session_id.as_ref())
                    {
                        self.mic.cancel();
                        self.listening.stop();
                        self.review_id = None;
                        self.handoff.reset();
                        self.standby.reset();
                        self.still = Default::default();
                        self.timer.clear_review();
                        self.end = None;
                        self.review_text.clear();
                        self.question.clear();
                        self.announce.clear();
                    }
                    self.snapshot = snapshot;
                }
                Err(e) => self.error = e.to_string(),
            }
        }
        self.switching.poll(self.snapshot.as_ref());
        self.comments.poll(
            self.snapshot.as_ref().filter(|_| !self.closing),
            &room.rundown.materials,
        );
        let interval = if self.mic.listening() {
            Duration::from_millis(40)
        } else if self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.scene["pending"] == true)
        {
            Duration::from_millis(65)
        } else if self
            .snapshot
            .as_ref()
            .is_some_and(|s| matches!(s.mode.as_str(), "native" | "test_pattern" | "scene"))
        {
            Duration::from_millis(220)
        } else {
            Duration::from_secs(2)
        };
        if !self.busy
            && self.last.elapsed() >= interval
            && !ui.input(|i| i.key_pressed(egui::Key::F9))
        {
            self.submit(Action::Inspect(
                self.preview_canvas,
                self.listening.needs_snapshot(),
                self.compare.request(),
            ));
        }
        ui.ctx().request_repaint_after(if self.busy {
            Duration::from_millis(100)
        } else {
            interval
        });
        ui.horizontal_wrapped(|ui| {
            ui.heading("直播中控");
            self.prompter.button(ui);
        });
        let feed = self.snapshot.as_ref().filter(|_| !self.closing).map_or(
            crate::production::prompter::Feed::Waiting,
            Snapshot::prompt_feed,
        );
        self.prompter.show(
            ui.ctx(),
            room.id,
            self.scenes
                .as_ref()
                .map_or(&[][..], scenes::Editor::saved_layouts),
            Some((&room.opening, &room.rundown)),
            feed,
        );
        ui.add_space(8.0);
        if self.closing {
            ui.label("正在结束本场并等待场次记录收尾…");
        }
        let covered = self
            .snapshot
            .as_ref()
            .is_some_and(|s| self.standby.show(ui, s, store));
        let human = covered
            || self
                .snapshot
                .as_ref()
                .is_some_and(|s| self.handoff.show(ui, s));
        if human {
            self.mic.cancel();
            self.review_id = None;
            self.review_text.clear();
        }
        if self.snapshot.is_none() {
            ui.horizontal(|ui| {
                ui.strong("节目源");
                ui.selectable_value(&mut self.source, Source::Scene, "场景制作");
                ui.selectable_value(&mut self.source, Source::External, "外部节目");
                ui.selectable_value(&mut self.source, Source::Actor, "虚拟角色");
                ui.selectable_value(&mut self.source, Source::Pattern, "测试信号");
            });
            if matches!(self.source, Source::Actor | Source::Scene) {
                ui.collapsing("直播问答模型 · 可选预热", |ui| {
                    ui.weak("先读取或输入本机 Ollama 模型名称，再点预热。普通直播无需启用。");
                    self.model.show(ui);
                });
            }
            if self.source == Source::Actor {
                ui.label(format!("当前角色 · {actor_name}"));
                ui.label("在「角色排练」选择 2D 或 3D 形象并编辑开场词，开播后由角色播报。");
            }
            if self.source == Source::Pattern {
                self.pattern
                    .get_or_insert_with(pattern::Panel::new)
                    .show(ui);
            } else {
                self.pattern = None;
            }
        }
        let source = self
            .snapshot
            .as_ref()
            .map_or(self.source, |s| match s.mode.as_str() {
                "scene" => Source::Scene,
                "native" => Source::Actor,
                "test_pattern" => Source::Pattern,
                _ => Source::External,
            });
        let generated = source != Source::External;
        if self.snapshot.is_none() {
            self.recording.configure(ui, generated);
            self.recording.clean_choice(ui, source == Source::Scene);
            if generated {
                self.video.show(ui, store, room.id);
                self.standby.setup(ui, store, room.id);
                self.mixer.setup(ui, source);
            }
        }
        let mut previewing = false;
        if source == Source::Scene {
            if self.scenes.is_none() {
                match store.scenes() {
                    Ok(deck) => self.scenes = Some(scenes::Editor::new(deck)),
                    Err(e) => {
                        ui.colored_label(ui.visuals().error_fg_color, format!("场景读取失败：{e}"));
                    }
                }
            }
            if self.snapshot.is_none() {
                self.card_deck.show_with(
                    ui,
                    self.video.profile.resolution,
                    &room.rundown.materials.cards,
                    None,
                    false,
                    crate::production::card_deck::Output::Room {
                        store,
                        send: &mut |_| false,
                    },
                );
            }
            if let Some(editor) = &mut self.scenes {
                if self.snapshot.is_none() && !self.starting {
                    editor
                        .poll_collection()
                        .0
                        .sync_cards(self.card_deck.saved_cards());
                    editor.prepare_polls(ui);
                }
                editor.use_capture_scope(&self.capture_scope);
                editor.select_actor(asset, actor_name);
                ui.group(|ui| editor.show(ui, store, room));
                let actual = self
                    .snapshot
                    .as_ref()
                    .and_then(|s| serde_json::from_value(s.programme["profile"].clone()).ok());
                let editable = !self.starting
                    && !self.closing
                    && !self.card_deck.reviewing()
                    && !self.comments.editing_card()
                    && self.snapshot.as_ref().is_none_or(|s| {
                        s.scene["playlist"]["active"] != true && !self.switching.locks_playlist(s)
                    });
                previewing = self.switching.rehearsal.show(
                    ui,
                    editor,
                    actual.as_ref().unwrap_or(&self.video.profile),
                    &mut self.switching.manual,
                    &mut self.playlist.list,
                    editable,
                );
                previewing |= editor.browsing(ui.ctx());
                if self.snapshot.is_none() {
                    self.playlist.show(
                        ui,
                        editor,
                        store,
                        self.card_deck.saved_cards(),
                        None,
                        !self.card_deck.reviewing() && !self.starting,
                    );
                }
                if self.snapshot.is_none() && editor.uses_actor(asset) {
                    ui.label(format!(
                        "本场预留角色 · {actor_name}。切入含形象的场景后可插播和问答。"
                    ));
                    ui.checkbox(&mut self.auto_host, "角色出场时自动播报房间开场词和节目单");
                }
            }
        } else if let Some(editor) = &mut self.scenes {
            editor.stop_preview();
        }
        if !self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.source == "publishing" && generated)
        {
            self.mic.cancel();
            self.listening.stop();
        } else if source == Source::Scene
            && self
                .snapshot
                .as_ref()
                .is_some_and(|s| !s.scene["renderer_pid"].is_u64() || s.scene["pending"] == true)
        {
            self.mic.cancel();
        }
        if !generated {
            ui.label(
                "启动接收后，从本机 OBS 等软件推送 RTMP 节目。转推保留原画幅，使用 H.264 视频和 AAC 音频。备用画面与静音请在上游切换。",
            );
            ui.horizontal(|ui| {
                ui.monospace(format!("rtmp://{}/live", self.input));
                if ui.button("复制服务器地址").clicked() {
                    ui.ctx().copy_text(format!("rtmp://{}/live", self.input));
                }
                if ui.button("复制输入推流码").clicked() {
                    ui.ctx().copy_text(self.ingest_key.clone());
                }
            });
        }
        ui.separator();
        if let Some(snapshot) = &self.snapshot {
            self.connection_checks.reset();
            let local_only = snapshot.destinations.is_empty();
            if !generated {
                crate::production::external::integrity(
                    ui,
                    &snapshot.ingest,
                    snapshot.source == "publishing",
                );
            }
            ui.label(match (snapshot.source.as_str(), source) {
                ("publishing", _) if covered => "正在进行备用画面控制，请核对中控确认状态",
                ("publishing", _) if local_only => "本地节目 · 未连接推流平台",
                ("publishing", Source::Actor) => "角色节目正在播出",
                ("publishing", Source::Scene) => "场景节目正在播出",
                ("publishing", Source::Pattern) => "测试信号正在播出",
                ("publishing", Source::External) => "正在接收节目",
                ("preparing", _) => "正在准备节目源与编码器",
                ("failed", _) => "节目源启动或编码失败",
                _ => "等待节目源",
            });
            if let Some(e) = &snapshot.source_error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            if snapshot.history["online"] == false
                || snapshot.history["lost"].as_u64().unwrap_or(0) > 0
            {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    "场次记录写入不完整，请检查数据盘并查看历史。",
                );
            }
            let mut action = self.recording.controls(ui, snapshot, generated, self.busy);
            let can_select = !human
                && !self.closing
                && self.end.is_none()
                && !self.mic.listening()
                && action.is_none()
                && (!self.busy || self.inspecting);
            self.comments
                .show(ui, snapshot, can_select, self.model.last_warm());
            if source == Source::Scene
                && let Some(editor) = self.scenes.as_mut()
                && !self.closing
                && self.end.is_none()
            {
                editor
                    .poll_collection()
                    .0
                    .sync_cards(self.card_deck.saved_cards());
                self.comments.graphics(ui, snapshot, editor);
                self.comments
                    .card_deck(ui, snapshot, store, &mut self.card_deck);
            }
            let reviewing_graphics = self.comments.editing_card() || self.card_deck.reviewing();
            let playlist_busy = source == Source::Scene
                && self.scenes.as_ref().is_some_and(|editor| {
                    self.playlist.show(
                        ui,
                        editor,
                        store,
                        self.card_deck.saved_cards(),
                        Some(snapshot),
                        !self.closing
                            && self.end.is_none()
                            && !reviewing_graphics
                            && !self.switching.locks_playlist(snapshot)
                            && action.is_none(),
                    )
                });
            let role = snapshot
                .standby
                .and_then(standby::Status::clock_gate)
                .zip(snapshot.handoff.filter(|v| v.can_ask()).map(|v| v.revision));
            if let Some(edit) = self.backup_voice.show(
                ui,
                snapshot.session_id.as_deref(),
                snapshot.backup_voice,
                role,
                !self.busy
                    && !self.closing
                    && self.end.is_none()
                    && action.is_none()
                    && snapshot.received.elapsed() < Duration::from_secs(3),
            ) {
                action = Some(Action::BackupVoice(edit));
            }
            if let Some(edit) = self.captions.show(
                ui,
                snapshot.session_id.as_deref(),
                snapshot.live_captions,
                !self.busy
                    && !self.closing
                    && self.end.is_none()
                    && action.is_none()
                    && snapshot.received.elapsed() < Duration::from_secs(3),
            ) {
                action = Some(Action::LiveCaptions(edit));
            }
            crate::production::gestures::script(ui, snapshot.gesture_cue);
            if let (Some(session), Some(gesture)) =
                (snapshot.session_id.as_deref(), snapshot.gesture)
                && let Some(edit) = crate::production::gestures::show(
                    ui,
                    session,
                    gesture,
                    !self.busy
                        && !self.closing
                        && self.end.is_none()
                        && action.is_none()
                        && snapshot
                            .standby
                            .and_then(standby::Status::clock_gate)
                            .is_some(),
                )
            {
                action = Some(Action::Gesture(edit));
            }
            if let (Some(id), Some(timer)) = (snapshot.session_id.as_deref(), snapshot.end_timer)
                && let Some(edit) = self.timer.live(
                    ui,
                    id,
                    timer,
                    snapshot.received.elapsed(),
                    !self.busy && self.end.is_none(),
                )
            {
                action = Some(Action::EndTimer(edit));
            }
            if let Some(Action::StopRecording(run)) = action {
                self.end = Some(standby::End::Recording(run));
                action = None;
            }
            if let Some(change) = self.mixer.live(ui, snapshot, self.busy) {
                action = Some(change);
            }
            if source == Source::Scene
                && snapshot.source == "publishing"
                && let Some(version) = snapshot.scene["version"].as_u64()
            {
                let pending = snapshot.scene["pending"] == true;
                transitions::progress(ui, &snapshot.scene["transition"]);
                if pending
                    && !human
                    && snapshot.scene["renderer_pid"].is_u64()
                    && ui
                        .add_enabled(!self.busy, egui::Button::new("打断播报"))
                        .clicked()
                {
                    action = Some(Action::Interrupt);
                }
                if let Some(name) = snapshot.host["name"].as_str() {
                    if snapshot.scene["host_present"] == true {
                        if snapshot.scene["renderer_pid"].is_null() {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                format!("正在恢复角色 · {name}，其他来源继续播出。"),
                            );
                        } else if !human {
                            ui.strong(format!("主持中 · {name}"));
                        } else {
                            ui.label(format!("形象待机 · {name}"));
                        }
                    } else {
                        ui.label(format!("待出场 · {name}"));
                    }
                }
                if let Some(edit) = self.curtain.show(
                    ui,
                    snapshot.session_id.as_deref(),
                    &snapshot.scene,
                    snapshot.standby.and_then(standby::Status::clock_gate),
                    !self.busy
                        && !self.closing
                        && self.end.is_none()
                        && action.is_none()
                        && snapshot.received.elapsed() < Duration::from_secs(3),
                    self.preview.as_ref().and_then(|(at, tex)| {
                        let pic = snapshot.preview.as_ref()?;
                        (!self.listening.active()
                            && pic.canvas == self.preview_canvas
                            && pic.sample_48k == *at
                            && crate::production::curtain::accepts_picture(&snapshot.scene, *at)
                            && snapshot.scene["sample_48k"]
                                .as_u64()
                                .is_none_or(|start| *at >= start)
                            && crate::production::monitor::now()
                                .checked_sub(pic.captured_ms)
                                .is_some_and(|age| age < orange_program::team::PREVIEW_FRESH_MS))
                        .then(|| (pic.canvas, tex.id()))
                    }),
                ) {
                    action = Some(Action::CaptureCover(edit));
                }
                if let Some(edit) = self.scene_timers.show_scene(
                    ui,
                    snapshot.session_id.as_deref(),
                    &snapshot.scene,
                    snapshot.standby.and_then(standby::Status::clock_gate),
                    !self.busy && !self.closing && self.end.is_none() && action.is_none(),
                ) {
                    action = Some(Action::SceneTimer(edit));
                }
                if let Some(edit) = self.media_fade.show(
                    ui,
                    snapshot.session_id.as_deref(),
                    &snapshot.media_fade,
                    &snapshot.scene["playlist"],
                    snapshot.standby.and_then(standby::Status::clock_gate),
                    !self.busy && !self.closing && self.end.is_none() && action.is_none(),
                ) {
                    action = Some(Action::MediaFade(edit));
                }
                if let Some(edit) = self.layer_mix.show(
                    ui,
                    snapshot.session_id.as_deref(),
                    &snapshot.scene,
                    snapshot.standby.and_then(standby::Status::clock_gate),
                    !self.busy && !self.closing && self.end.is_none() && action.is_none(),
                ) {
                    action = Some(Action::LayerMix(edit));
                }
                if let Some(edit) = self.placement.show(
                    ui,
                    snapshot.session_id.as_deref(),
                    &snapshot.scene,
                    snapshot.standby.and_then(standby::Status::clock_gate),
                    !self.busy && !self.closing && self.end.is_none() && action.is_none(),
                ) {
                    action = Some(Action::PlaceLayers(edit));
                }
                if let Some(edit) = self.scene_text.show(
                    ui,
                    snapshot.session_id.as_deref(),
                    &snapshot.scene,
                    snapshot.standby.and_then(standby::Status::clock_gate),
                    !self.busy && !self.closing && self.end.is_none() && action.is_none(),
                ) {
                    action = Some(Action::SceneText(edit));
                }
                if let Some(edit) = self.slides.controls(
                    ui,
                    snapshot.session_id.as_deref(),
                    &snapshot.scene,
                    snapshot.standby.and_then(standby::Status::clock_gate),
                    !self.busy && !self.closing && self.end.is_none() && action.is_none(),
                ) {
                    action = Some(Action::Slideshow(edit));
                }
                if let Some(command) = self.media_desk.show(
                    ui,
                    snapshot.session_id.as_deref(),
                    &snapshot.scene,
                    snapshot.standby.and_then(standby::Status::clock_gate),
                    !self.busy && !self.closing && self.end.is_none() && action.is_none(),
                ) {
                    action = Some(Action::Media(command));
                }
                if let Some(sources) = snapshot.scene["capture_sources"].as_array() {
                    for source in sources {
                        let label = match source["kind"].as_str() {
                            Some("window") => "窗口",
                            Some("display") => "整个显示器",
                            Some("camera") => "摄像头",
                            _ => "本机视频",
                        };
                        let state = if covered {
                            "后台采集"
                        } else {
                            "播出来源"
                        };
                        let shared = !pending
                            && source["layer"]
                                .as_u64()
                                .and_then(|id| {
                                    snapshot.scene["capture_instances"][id.to_string()].as_u64()
                                })
                                .is_some_and(|instance| {
                                    self.scenes
                                        .as_ref()
                                        .is_some_and(|editor| editor.uses_capture(instance))
                                });
                        let link = if shared {
                            " · 与预览共用采集"
                        } else {
                            ""
                        };
                        let protection = if source["standby_on_loss"] == true {
                            " · 中断时整场切备用"
                        } else {
                            ""
                        };
                        ui.label(format!(
                            "{state} · {label} #{}{protection}{link}",
                            source["layer"]
                        ));
                    }
                }
                scenes::on_air_health(ui, &snapshot.scene);
                if let Some(delays) = snapshot.scene["capture_delays"].as_object() {
                    for (id, value) in delays {
                        if let (Ok(layer), Ok(status)) =
                            (id.parse(), serde_json::from_value(value.clone()))
                        {
                            scenes::timing_status(ui, "节目", layer, status);
                        }
                    }
                }
                crate::production::mix_memory::take::status(ui, &snapshot.scene);
                if let Some(issues) = snapshot.scene["capture_issues"].as_object() {
                    for (id, issue) in issues {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            format!(
                                "播出图层 #{id} · {}。请重选来源后切到直播。",
                                issue.as_str().unwrap_or("采集中断")
                            ),
                        );
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!(
                        "{} · {} · 第 {} 版",
                        if covered { "后台场景" } else { "播出中" },
                        snapshot.scene["name"].as_str().unwrap_or("场景"),
                        version + 1
                    ));
                });
                let enabled = !self.closing
                    && self.end.is_none()
                    && !pending
                    && !reviewing_graphics
                    && !playlist_busy
                    && action.is_none();
                if snapshot.scene["take_version"] == 1 {
                    self.switching.show(
                        ui,
                        snapshot,
                        self.scenes.as_mut(),
                        enabled && (!self.busy || self.inspecting),
                        previewing,
                    );
                } else if let Some(draft) = self.scenes.as_ref().and_then(|s| s.ready()) {
                    // Older room workers only understand direct takes.
                    if draft
                        .host()
                        .is_some_and(|key| snapshot.host["digest"] != key)
                    {
                        ui.label("本场未预留这个版本的形象，请使用本场绑定的角色或下场再切入。");
                    } else if let Some(spec) = ui
                        .horizontal_wrapped(|ui| {
                            self.switching.manual.controls(
                                ui,
                                &draft.name,
                                enabled && !self.busy,
                                snapshot.scene.get("transition").is_some(),
                                "切到直播",
                                !previewing,
                            )
                        })
                        .inner
                    {
                        action = Some(Action::TakeScene(version, draft.clone(), spec));
                    }
                }
            }
            if generated && snapshot.source == "publishing" {
                if !human && let Some(segments) = snapshot.rundown["segments"].as_array() {
                    let run = &snapshot.rundown;
                    let index = run["index"].as_u64().map(|i| i as usize);
                    let state = run["state"].as_str().unwrap_or("");
                    let title = index
                        .and_then(|i| segments.get(i))
                        .and_then(|s| s["title"].as_str())
                        .unwrap_or("节目单已结束");
                    let mut op = None;
                    ui.group(|ui| {
                        ui.strong(format!("节目单 · 第 {} 轮 · {title}", run["cycle"]));
                        ui.label(format!(
                            "{}　{:.1} / {:.1} 秒",
                            match state {
                                "playing" => "正在播报",
                                "pausing" => "正在暂停",
                                "paused" => "已暂停",
                                "held" => "等待恢复",
                                "interrupted" => "人工插播中",
                                "waiting_output" => "等待目的地",
                                "completed" => "已播完",
                                "failed" => "素材准备失败",
                                _ => "正在准备",
                            },
                            run["position_ms"].as_u64().unwrap_or(0) as f64 / 1000.,
                            run["total_ms"].as_u64().unwrap_or(0) as f64 / 1000.
                        ));
                        if let Some(error) = run["error"].as_str() {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                        ui.horizontal_wrapped(|ui| {
                            let resume =
                                matches!(state, "paused" | "held" | "completed" | "failed");
                            if ui
                                .add_enabled(
                                    !self.busy,
                                    egui::Button::new(if resume {
                                        "恢复 / 重播"
                                    } else {
                                        "暂停节目单"
                                    }),
                                )
                                .clicked()
                            {
                                op = Some(json!({"action":if resume{"resume"}else{"pause"}}));
                            }
                            if ui
                                .add_enabled(
                                    !self.busy && index.is_some(),
                                    egui::Button::new("跳过本段"),
                                )
                                .clicked()
                            {
                                op = Some(json!({"action":"skip"}));
                            }
                            egui::ComboBox::from_id_salt("live-script-jump")
                                .selected_text("定位段落")
                                .show_ui(ui, |ui| {
                                    for (i, s) in segments.iter().enumerate() {
                                        if ui
                                            .selectable_label(
                                                index == Some(i),
                                                format!(
                                                    "{}　{}",
                                                    i + 1,
                                                    s["title"].as_str().unwrap_or("")
                                                ),
                                            )
                                            .clicked()
                                        {
                                            op = Some(json!({"action":"jump","index":i}));
                                        }
                                    }
                                });
                        });
                    });
                    if let Some(operation) = op
                        && !self.busy
                    {
                        match crate::secrets::token() {
                            Ok(id) => {
                                action = Some(Action::Script(
                                    id,
                                    run["revision"].as_u64().unwrap_or(0),
                                    operation,
                                ))
                            }
                            Err(e) => self.error = e.to_string(),
                        }
                    }
                }
                ui.horizontal(|ui| {
                    for canvas in [Canvas::Landscape, Canvas::Portrait] {
                        if snapshot.recording_canvas == Some(canvas)
                            || snapshot
                                .destinations
                                .iter()
                                .any(|o| o.canvas == Some(canvas))
                        {
                            ui.selectable_value(&mut self.preview_canvas, canvas, canvas.label());
                        }
                    }
                });
                let still_gate = (snapshot.source == "publishing"
                    && !self.closing
                    && self.end.is_none()
                    && snapshot.received.elapsed() < Duration::from_secs(3))
                .then(|| snapshot.standby.and_then(standby::Status::clock_gate))
                .flatten();
                self.still.show(
                    ui,
                    snapshot.session_id.as_deref().unwrap_or_default(),
                    &snapshot.still_canvases,
                    still_gate,
                    &snapshot.scene,
                    || Some(self.standby.endpoint()),
                );
                let routes = snapshot.monitor_routes == 1
                    && snapshot.source == "publishing"
                    && snapshot
                        .standby
                        .and_then(standby::Status::clock_gate)
                        .is_some();
                let file = routes
                    .then(|| Tap::recording(&snapshot.recording, self.preview_canvas))
                    .flatten();
                let listening = snapshot.session_id.as_deref().is_some_and(|id| {
                    let stream = routes
                        && snapshot
                            .destinations
                            .iter()
                            .any(|d| d.canvas == Some(self.preview_canvas));
                    self.listening
                        .select_source(ui, id, self.preview_canvas, stream, file);
                    self.listening.show(
                        ui,
                        store,
                        settings,
                        id,
                        self.preview_canvas,
                        &snapshot.scene,
                    )
                });
                self.compare.choose(
                    ui,
                    snapshot.session_id.as_deref(),
                    self.preview_canvas,
                    file.filter(|_| {
                        snapshot.compare_canvas == Some(self.preview_canvas)
                            && snapshot.recording["clean"] == true
                    }),
                    self.listening.active(),
                );
                if !listening
                    && !self.listening.active()
                    && let Some((at, tex)) = &self.preview
                    && snapshot.preview.as_ref().is_some_and(|p| {
                        p.canvas == self.preview_canvas
                            && p.sample_48k == *at
                            && crate::production::curtain::accepts_picture(&snapshot.scene, *at)
                            && crate::production::monitor::now()
                                .checked_sub(p.captured_ms)
                                .is_some_and(|age| age < orange_program::team::PREVIEW_FRESH_MS)
                    })
                    && !self.compare.show(ui, *at, tex, &snapshot.recording_preview)
                {
                    crate::viewing::programme_texture(ui, tex);
                }
                crate::production::dashboard::encoders(ui, &snapshot.programme);
                if snapshot.programme["rendering"] == false {
                    ui.label("角色渲染暂时中断，正在发送备用画面。");
                }
                if let Some(frame) = snapshot.programme["frame"].as_u64() {
                    let timing = if let Some(fps) = snapshot.programme["actual_fps"].as_f64() {
                        format!(" · {fps:.1} fps")
                    } else {
                        String::new()
                    };
                    let seconds = snapshot.programme["sample_48k"]
                        .as_u64()
                        .map_or(frame / 25, |n| n / 48000);
                    if let Ok(p) = serde_json::from_value::<orange_program::video::Profile>(
                        snapshot.programme["profile"].clone(),
                    ) {
                        ui.label(format!("本场输出 · {}", p.description()));
                    }
                    ui.label(format!("节目时长 {seconds} 秒{timing}"));
                }
            }
            if !human
                && (source == Source::Actor
                    || (source == Source::Scene
                        && snapshot.scene["renderer_pid"].is_u64()
                        && snapshot.scene["pending"] != true))
                && snapshot.source == "publishing"
            {
                ui.add(
                    egui::TextEdit::multiline(&mut self.announce)
                        .desired_rows(2)
                        .char_limit(2000)
                        .hint_text("本场插播词"),
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !self.busy && !self.announce.trim().is_empty(),
                            egui::Button::new("插播到直播"),
                        )
                        .clicked()
                    {
                        match crate::secrets::token() {
                            Ok(id) => {
                                action = Some(Action::Speak(id, self.announce.trim().to_owned()))
                            }
                            Err(e) => self.error = e.to_string(),
                        }
                    }
                    if ui
                        .add_enabled(!self.busy, egui::Button::new("打断播报"))
                        .clicked()
                    {
                        action = Some(Action::Interrupt);
                    }
                });
                if let Some(state) = snapshot.cue["state"].as_str() {
                    if state != "awaiting_review"
                        && let Some(label) =
                            crate::production::chat::Desk::selection_label(&snapshot.cue["comment"])
                    {
                        ui.strong(label);
                    }
                    ui.label(match state {
                        "thinking" => "正在等待本机模型回答",
                        "synthesizing" => "正在合成语音",
                        "speaking" => "正在播报",
                        "failed" => "本轮播报失败",
                        "cancelled" => "已打断",
                        "expired" => "等待已超时，本轮不会播出",
                        "awaiting_review" => "回答等待人工审核",
                        "approved" => "已批准播出",
                        "rejected" => "回答已丢弃",
                        "finished" => "播报结束",
                        _ => "待机",
                    });
                }
                if let Some(text) = snapshot.cue["utterance"].as_str() {
                    ui.label(text);
                }
                if snapshot.cue["state"] == "awaiting_review"
                    && snapshot.cue["guide"].is_null()
                    && let Some(id) = snapshot.cue["generation"].as_u64()
                {
                    if self.review_id != Some(id) {
                        self.review_id = Some(id);
                        self.review_text = snapshot.cue["draft"].as_str().unwrap_or("").into();
                    }
                    if let Some(review) = self.comments.review(
                        ui,
                        snapshot,
                        id,
                        self.busy || action.is_some(),
                        &mut self.review_text,
                    ) {
                        action = Some(review);
                    }
                } else {
                    self.review_id = None;
                    self.review_text.clear();
                }
                if let Some(refs) = snapshot.cue["material_refs"].as_array()
                    && !refs.is_empty()
                {
                    ui.label(format!(
                        "参考资料：{}",
                        refs.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("、")
                    ));
                }
                if let Some(err) = snapshot.cue["error"].as_str() {
                    ui.colored_label(ui.visuals().error_fg_color, err);
                }
                ui.separator();
                let (guided, cmd) = self.comments.materials(
                    ui,
                    snapshot,
                    self.model.name(),
                    !self.busy
                        && action.is_none()
                        && self.end.is_none()
                        && !self.closing
                        && !self.mic.listening(),
                );
                if guided {
                    self.mic.cancel();
                    self.listening.question(false, settings);
                    if let Some(op) = cmd {
                        action = Some(op);
                    }
                } else {
                    ui.strong("直播问答");
                    if let Some(cmd) = crate::production::host::answer_history::show(
                        ui,
                        &snapshot.dialogue_memory,
                        role.is_some()
                            && !self.busy
                            && action.is_none()
                            && !self.closing
                            && self.end.is_none()
                            && !self.mic.context_busy(),
                    ) {
                        action = Some(Action::DialogueContext(cmd));
                    }
                    crate::production::host::response_time::show(
                        ui,
                        &snapshot.text_timing,
                        &snapshot.dictation_timing,
                    );
                    self.model.show(ui);
                    let ask_model = if self.model.can_ask() {
                        self.model.name()
                    } else {
                        ""
                    };
                    let automatic = if action.is_none()
                        && !reviewing_graphics
                        && self.end.is_none()
                        && !self.closing
                        && (!self.busy || self.inspecting)
                    {
                        self.mic.show(ui, snapshot, ask_model, &mut self.question)
                    } else {
                        if self.end.is_some() || self.closing || !ui.input(|i| i.focused) {
                            self.mic.cancel();
                        } else {
                            self.mic.drop_capture();
                        }
                        None
                    };
                    self.listening.question(self.mic.listening(), settings);
                    ui.add(
                        egui::TextEdit::multiline(&mut self.question)
                            .desired_rows(2)
                            .char_limit(800)
                            .hint_text("向正在直播的角色提问"),
                    );
                    let typed = ui
                        .add_enabled(
                            !self.busy
                                && action.is_none()
                                && !self.question.trim().is_empty()
                                && !ask_model.is_empty()
                                && snapshot.cue["state"] != "awaiting_review",
                            egui::Button::new(if snapshot.voice_input["review"] == true {
                                "生成待审回答"
                            } else {
                                "回答并播出"
                            }),
                        )
                        .clicked();
                    let ask = if typed {
                        Some(crate::production::host::response_time::typed(
                            ask_model,
                            &self.question,
                            false,
                            &snapshot.text_timing,
                        ))
                    } else if self.question.is_empty() {
                        automatic
                    } else {
                        None
                    };
                    if let Some(cmd) = ask {
                        self.mic.drop_capture();
                        match crate::secrets::token() {
                            Ok(id) => action = Some(Action::Ask(id, cmd)),
                            Err(e) => self.error = e.to_string(),
                        }
                    }
                }
            } else {
                self.mic.cancel();
                self.listening.question(false, settings);
            }
            let elapsed = snapshot.received.elapsed().as_millis() as u64;
            crate::resources::live(ui, snapshot.resources.as_ref());
            let mut rates = crate::production::capacity::Rates::default();
            for target in &snapshot.destinations {
                rates.add(
                    target.enabled,
                    target
                        .current(elapsed)
                        .and_then(|_| target.quality["media_kbps"].as_u64()),
                    target.loopback,
                );
            }
            self.planner.live(ui, rates);
            use crate::production::continuity;
            let lane = |target: &Output| {
                target.current(elapsed)?;
                continuity::fresh(target.tracks?.aged(elapsed), target.media_runs?)
            };
            if snapshot.destinations.len() > 1
                && snapshot
                    .destinations
                    .iter()
                    .any(|t| t.media_runs.is_some() && t.current(elapsed).is_some())
            {
                let live = snapshot
                    .destinations
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| lane(t).map(|span| (i + 1, span)))
                    .collect::<Vec<_>>();
                continuity::show_pairs(ui, continuity::pairs(&live));
            }
            for (i, target) in snapshot.destinations.iter().enumerate() {
                let age = target.progress_age_ms.map(|v| v.saturating_add(elapsed));
                let connection = target.current(elapsed);
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("目标 {} · {}", i + 1, target.destination));
                    if !target.transport.is_empty() {
                        ui.label(target.transport.to_ascii_uppercase());
                    }
                    if target.platform != Platform::Custom {
                        ui.label(target.platform.name());
                    }
                    if let Some(canvas) = target.canvas {
                        ui.label(canvas.label());
                    }
                    let label = match target.state.as_str() {
                        _ if !target.enabled => "已停用",
                        "sending" if connection.is_none() => "发送进度待确认",
                        "sending" => "正在发送",
                        "retrying" => "断线重试",
                        "waiting_keyframe" => "等待关键帧",
                        "connecting" => "正在连接",
                        "waiting_source" => "等待输入",
                        "stopped" => "已停止",
                        _ => "状态未知",
                    };
                    if target.error_kind.as_deref() == Some("tls_handshake") {
                        ui.label("TLS 握手失败，请检查证书、主机名及服务端配置");
                    }
                    ui.label(format!(
                        "{label} · 本次连接 {:.2} MiB",
                        target.media_bytes as f64 / 1048576.0
                    ));
                    if target.enabled && target.state == "sending" {
                        if connection.is_some()
                            && let Some(t) = target.tracks
                        {
                            crate::production::dashboard::tracks(ui, t.aged(elapsed));
                            continuity::show_lane(ui, lane(target));
                        }
                        if age.is_some_and(|n| n > orange_program::viewing::SEND_PROGRESS_MS) {
                            ui.colored_label(ui.visuals().warn_fg_color, "超过 3 秒未收到发送进度");
                        } else if connection.is_some()
                            && let (Some(rate), Some(fps)) = (
                                target.quality["media_kbps"].as_u64(),
                                target.quality["video_fps"].as_f64(),
                            )
                        {
                            ui.label(format!("{rate} kbps · {fps:.1} fps"));
                        }
                    }
                    if ui
                        .add_enabled(
                            !self.busy,
                            egui::Button::new(if target.enabled {
                                "单独停推"
                            } else {
                                "恢复推流"
                            }),
                        )
                        .clicked()
                    {
                        action = Some(Action::Toggle(target.destination.clone(), !target.enabled));
                    }
                    if target.enabled
                        && target.state == "retrying"
                        && let Some(expected) = crate::production::dashboard::retry_button(
                            ui,
                            target.retry_ticket,
                            target.retry_in_ms.map(|v| v.saturating_sub(elapsed)),
                            !self.busy,
                        )
                    {
                        action = Some(Action::RetryOutput(target.destination.clone(), expected));
                    }
                });
                let current = target.reconnect_for.filter(|n| {
                    *n == target.connection && target.enabled && target.state == "sending"
                });
                if let Some(number) = self.reconnect.show(
                    ui,
                    snapshot.session_id.as_deref(),
                    &target.destination,
                    i + 1,
                    current,
                    elapsed < 3000
                        && !self.busy
                        && !self.closing
                        && self.end.is_none()
                        && action.is_none()
                        && snapshot.source == "publishing",
                ) {
                    action = Some(Action::ReconnectOutput(target.destination.clone(), number));
                }
                if target.enabled && (target.state != "sending" || connection.is_some()) {
                    crate::production::dashboard::link(
                        ui,
                        &target.state,
                        target.error_kind.as_deref(),
                        serde_json::from_value(target.quality.clone()).ok(),
                    );
                }
                if target.quality.is_object() {
                    let n = |key: &str| target.quality[key].as_u64().unwrap_or(0);
                    ui.weak(format!("重试 {} 次 · 本机漏发 {} 帧 · 发送队列峰值 {} 包 · 队列溢出 {} 包",
                        n("retries"),n("skipped_frames"),n("queue_peak"),n("lagged_packets")))
                        .on_hover_text("按本机成功写出的相邻视频帧序号统计缺口，含断线后等待关键帧的间隔。主动停推不计，平台播放质量需另行核对。");
                }
                if let Some(session) = &snapshot.session_id {
                    let connection = connection.unwrap_or_default();
                    let current = target.viewing.iter().filter(|v| {
                        v.check.connection == connection
                            && v.check.destination == target.destination
                            && v.check.valid()
                    });
                    ui.push_id(("viewing", &target.destination), |ui| {
                        if let Some(check) =
                            self.viewer
                                .show(ui, session, &target.destination, connection, current)
                        {
                            action = Some(Action::ViewerCheck(check));
                        }
                    });
                }
            }
            ui.add_space(12.0);
            if ui
                .add_enabled(
                    !self.busy,
                    egui::Button::new(if local_only {
                        "结束本场录制"
                    } else if snapshot.recording.is_null() {
                        "停止本场转推"
                    } else {
                        "结束本场推流与录制"
                    }),
                )
                .clicked()
            {
                self.end = Some(standby::End::Broadcast);
            }
            if let Some(end) = self.end
                && let Some(ok) = end.prompt(ui, snapshot, self.busy)
            {
                self.end = None;
                if ok {
                    action = Some(match end {
                        standby::End::Broadcast => {
                            self.mic.cancel();
                            Action::Stop
                        }
                        standby::End::Recording(run) => Action::StopRecording(run),
                    });
                }
            }
            ui.label("关闭工作台窗口后，节目在后台继续。重新打开此页可以接管本场。");
            if let Some(cmd) = action {
                self.submit(cmd);
            }
        } else {
            let streaming = self.recording.streaming();
            self.connection_checks
                .begin(0, if streaming { self.inputs.len() } else { 0 });
            if streaming {
                ui.label("填写平台提供的服务器地址和推流码。可只填写一个目标。");
            }
            for (i, target) in self.inputs.iter_mut().enumerate().filter(|_| streaming) {
                ui.group(|ui| {
                    ui.strong(format!("目的地 {}", i + 1));
                    egui::ComboBox::from_id_salt(("platform", i))
                        .selected_text(target.platform.name())
                        .show_ui(ui, |ui| {
                            for platform in [
                                Platform::Custom,
                                Platform::Youtube,
                                Platform::Twitch,
                                Platform::Bilibili,
                                Platform::Douyin,
                            ] {
                                ui.selectable_value(
                                    &mut target.platform,
                                    platform,
                                    platform.name(),
                                );
                            }
                        });
                    ui.label(target.platform.instructions());
                    if generated {
                        ui.horizontal(|ui| {
                            for canvas in [Canvas::Landscape, Canvas::Portrait] {
                                ui.selectable_value(&mut target.canvas, canvas, canvas.label());
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label("服务器");
                        crate::publish_target::server_input(
                            ui,
                            &mut target.server,
                            &mut target.key,
                            &mut self.error,
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("推流码");
                        ui.add(egui::TextEdit::singleline(&mut target.key).password(true));
                    });
                    crate::publish_target::combined(
                        ui,
                        i + 1,
                        &mut target.combined,
                        &mut target.server,
                        &mut target.key,
                        &mut self.error,
                    );
                    crate::publish_target::trust(
                        ui,
                        i + 1,
                        &target.server,
                        &mut target.trust_anchor,
                        &mut self.error,
                    );
                    self.connection_checks.show(
                        ui,
                        i + 1,
                        &target.server,
                        !target.combined.is_empty(),
                        target.trust_anchor.as_ref(),
                    );
                });
            }
            let complete = self.inputs.iter().all(|t| {
                t.server.trim().is_empty() == t.key.trim().is_empty()
                    && crate::publish_target::ready(&t.combined, &t.key).is_ok()
            });
            let draft = self.scenes.as_ref().and_then(|s| s.ready());
            let with_host = source == Source::Scene
                && self.scenes.as_ref().is_some_and(|s| s.uses_actor(asset));
            let spec = self.recording.spec(generated);
            let ready = (!streaming
                || (complete && self.inputs.iter().any(|t| !t.server.trim().is_empty())))
                && (!self.recording.enabled() || spec.is_some())
                && (source != Source::Scene || draft.is_some());
            if streaming && (!complete || self.inputs.iter().all(|t| t.server.trim().is_empty())) {
                ui.weak("请完整填写至少一组服务器与推流码，或切换为仅录制。");
            }
            if self.recording.enabled() && spec.is_none() {
                ui.weak("请选择有效的录像目录。");
            }
            if source == Source::Scene && draft.is_none() {
                ui.weak("请先确认场景已保存，采集来源、素材和预览都已就绪。");
            }
            let previous = self.opening_inputs.clone();
            ui.add_enabled_ui(!self.busy, |ui| {
                crate::production::opening::show(
                    ui,
                    &mut self.opening_inputs,
                    source == Source::Scene,
                    self.scenes.as_ref(),
                    &mut self.curtain,
                );
            });
            if self.opening_inputs != previous {
                self.preflight = Default::default();
            }
            self.timer.setup(ui);
            self.preflight.show(ui, &mut self.planner);
            let check_only = ui
                .add_enabled(ready && !self.busy, egui::Button::new("开播前检查"))
                .on_hover_text(
                    "检查本机设备、素材、端口、录像目录和编码器。不连接平台，不创建场次。",
                )
                .clicked();
            let start = ui
                .add_enabled(
                    ready && !self.busy,
                    egui::Button::new(match source {
                        _ if !streaming => "开始仅录制",
                        _ if self.recording.enabled() => "开始推流并录制",
                        Source::Scene => "开始场景直播",
                        Source::Actor => "开始角色直播",
                        Source::External => "启动接收与转推",
                        Source::Pattern => "开始推送测试信号",
                    }),
                )
                .clicked();
            if start || check_only {
                let host = if source == Source::Actor || with_host {
                    let automatic = source == Source::Actor || self.auto_host;
                    let mut rundown = room.rundown.clone();
                    if !automatic {
                        rundown.items.clear();
                        rundown.opening_gestures.clear();
                        rundown.looping = false;
                    }
                    if let Err(e) = rundown.validate(true) {
                        self.error = e;
                        return;
                    }
                    rundown.freeze(asset.content_digest().ok());
                    Some(Box::new(NativeStart {
                        rundown,
                        name: actor_name.to_owned(),
                        asset: asset.clone(),
                        opening: if automatic {
                            room.opening.clone()
                        } else {
                            String::new()
                        },
                    }))
                } else {
                    None
                };
                let targets = self
                    .inputs
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| streaming && !t.server.trim().is_empty())
                    .map(|(i, t)| {
                        (
                            format!("output-{}", i + 1),
                            Target {
                                trust_anchor: t.trust_anchor.clone(),
                                platform: t.platform,
                                combined: String::new(),
                                canvas: t.canvas,
                                server: t.server.trim().into(),
                                key: t.key.trim().into(),
                            },
                        )
                    })
                    .collect();
                for target in self.inputs.iter().filter(|_| streaming) {
                    if target.server.trim().is_empty() {
                        continue;
                    }
                    if let Some(anchor) = &target.trust_anchor
                        && let Err(e) =
                            orange_program::output::server_url(target.server.trim(), "check")
                                .and_then(|url| anchor.validate(&url))
                    {
                        self.error = e.into();
                        return;
                    }
                }
                let saved = if check_only {
                    Ok(())
                } else if streaming {
                    serde_json::to_vec(&self.inputs)
                        .map_err(std::io::Error::other)
                        .and_then(|bytes| {
                            store
                                .save_destinations(room, &bytes)
                                .map_err(std::io::Error::other)
                        })
                } else {
                    store.prepare_session(room, None).map_err(io::Error::other)
                };
                match saved {
                    Ok(()) => {
                        let id = match crate::secrets::token() {
                            Ok(id) => id,
                            Err(e) => {
                                self.error = e.to_string();
                                return;
                            }
                        };
                        let actor_key = match asset {
                            orange_avatar::Asset::Builtin { id } => id,
                            orange_avatar::Asset::Directory { digest, .. } => digest,
                        };
                        let spec = Launch {
                            id,
                            room_id: room.id,
                            revision: room.revision,
                            title: room.title.clone(),
                            actor_key: match source {
                                Source::Scene if with_host => actor_key.clone(),
                                Source::Scene => "scene".into(),
                                Source::Actor => actor_key.clone(),
                                Source::External => "RTMP".into(),
                                Source::Pattern => "test_pattern".into(),
                            },
                        };
                        let start_source = match source {
                            Source::Scene => {
                                StartSource::Scene(draft.expect("validated scene").clone(), host)
                            }
                            Source::External => StartSource::External,
                            Source::Pattern => StartSource::Pattern(
                                self.pattern.as_ref().map(|p| p.signal).unwrap_or_default(),
                            ),
                            Source::Actor => StartSource::Actor(host.expect("actor configuration")),
                        };
                        let mix = generated.then(|| Box::new(self.mixer.selection()));
                        let mut check = self.preflight.task(
                            check_only,
                            self.timer.seconds(),
                            self.video.profile.clone(),
                            self.standby.slate.clone(),
                            self.standby.backup.selected.clone(),
                        );
                        if source == Source::Scene {
                            check.opening_inputs = self.opening_inputs.clone();
                        }
                        self.submit(Action::Start(
                            targets,
                            start_source,
                            spec,
                            self.recording.spec(generated),
                            mix,
                            Box::new(check),
                        ))
                    }
                    Err(e) => self.error = format!("保存目的地失败：{e}"),
                }
            }
        }
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_publish_address_keeps_signed_query_with_private_stream_name() {
        let (server, key) =
            split_publish_url("rtmps://example.test:443/live/stream?sig=a/b%2B").unwrap();
        assert_eq!(server, "rtmps://example.test/live");
        assert_eq!(key, "stream?sig=a/b%2B");
        for bad in [
            "https://example.test/live/key",
            "rtmp://example.test/key",
            "rtmp://example.test/live/",
            "rtmp://user:password@example.test/live/key",
        ] {
            assert!(split_publish_url(bad).is_err());
        }
        let old: Target =
            serde_json::from_value(json!({"server":"rtmp://example.test/live","key":"test"}))
                .unwrap();
        assert_eq!(old.platform, Platform::Custom);
    }
    #[test]
    #[ignore = "requires built worker in ORANGE_TEST_MEDIA_WORKER and local TCP"]
    fn desktop_reopens_existing_worker_and_stops_it() {
        let address = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let create = || Manager {
            executable: std::env::var_os("ORANGE_TEST_MEDIA_WORKER").unwrap().into(),
            input: "127.0.0.1:0".parse().unwrap(),
            address,
            token: "test-only-manager-1234567890123456789012".into(),
            ingest_key: "test-only".into(),
        };
        let first = create();
        let target = Target {
            trust_anchor: None,
            platform: Platform::Custom,
            combined: String::new(),
            canvas: Canvas::default(),
            server: "rtmp://127.0.0.1:9/live".into(),
            key: "test".into(),
        };
        let initial = first
            .start(
                vec![("output-1".into(), target)],
                StartSource::External,
                None,
                None,
                None,
                None,
            )
            .unwrap()
            .unwrap();
        drop(first);
        let second = create();
        let result = (|| -> io::Result<()> {
            assert_eq!(initial.source, "idle");
            assert!(request(address, "not-authorized", json!({"command":"shutdown"})).is_err());
            let state = second
                .execute(Action::Toggle("output-1".into(), false), None)?
                .unwrap();
            assert!(!state.destinations[0].enabled);
            let restored = second
                .start(vec![], StartSource::External, None, None, None, None)?
                .unwrap();
            assert_eq!(restored.destinations[0].state, "stopped");
            Ok(())
        })();
        second.execute(Action::Stop, None).unwrap();
        result.unwrap();
    }
}

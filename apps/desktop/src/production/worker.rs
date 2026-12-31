//! The input pipe owns a new studio output until an explicit background
//! handoff. Reopening a room never starts a second media process.
pub(crate) mod audio_check;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) mod rescue;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) mod trial;
use eframe::egui;
use orange_program::{
    canvas::Canvas,
    preflight::Report,
    scene::{
        Input, Scene,
        capture::{Kind, Target},
    },
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, &'static str>;
const CLOSED: &str = "媒体进程已退出，请检查输出配置";
const BROKEN: &str = "媒体进程通信中断";
fn command(path: &Path) -> Command {
    let mut c = Command::new(path);
    #[cfg(test)]
    if let Some(home) = std::env::var_os("ORANGE_OUTPUT_TEST_HOME") {
        c.env("LOCALAPPDATA", &home).env("HOME", home);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    c
}
fn send(child: &mut Child, config: &Value) -> Result<()> {
    let mut raw = serde_json::to_vec(config).map_err(|_| "节目设置无效")?;
    if raw.len() > 255 * 1024 {
        return Err("节目设置过大");
    }
    raw.push(b'\n');
    child
        .stdin
        .as_mut()
        .ok_or(CLOSED)?
        .write_all(&raw)
        .map_err(|_| BROKEN)
}
struct Process(Child, bool);
impl Process {
    fn owned(child: Child) -> Self {
        Self(child, false)
    }
    fn wait(&mut self, limit: Duration) -> Result<()> {
        let start = Instant::now();
        loop {
            if let Some(status) = self.0.try_wait().map_err(|_| CLOSED)? {
                return if status.success() {
                    Ok(())
                } else {
                    Err(CLOSED)
                };
            }
            if start.elapsed() > limit {
                return Err("等待媒体进程结束超时，请检查录像文件");
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if self.1 {
            return;
        }
        self.0.stdin.take();
        if self.wait(Duration::from_secs(5)).is_err() && matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
pub(super) fn encoders(exe: &Path) -> Result<Vec<orange_program::video::Encoder>> {
    let mut p = Process::owned(command(exe).arg("--encoders").spawn().map_err(|_| CLOSED)?);
    p.0.stdin.take();
    let stdout = p.0.stdout.take().ok_or(CLOSED)?;
    let read = thread::spawn(move || {
        let mut bytes = vec![];
        stdout.take(65536).read_to_end(&mut bytes).map(|_| bytes)
    });
    p.wait(Duration::from_secs(10))?;
    let bytes = read.join().map_err(|_| BROKEN)?.map_err(|_| BROKEN)?;
    serde_json::from_slice(&bytes).map_err(|_| "无法读取编码器列表")
}

pub(super) fn inspect(exe: &Path, config: &Value) -> Result<Report> {
    inspect_with(command(exe), config)
}
fn inspect_with(mut worker: Command, config: &Value) -> Result<Report> {
    let mut p = Process::owned(
        worker
            .args(["--preflight", "--studio-output"])
            .spawn()
            .map_err(|_| "找不到可用的媒体进程")?,
    );
    send(&mut p.0, &json!({"preflight":config}))?;
    p.0.stdin.take();
    let stdout = p.0.stdout.take().ok_or(CLOSED)?;
    let read = thread::spawn(move || {
        let mut bytes = vec![];
        stdout.take(32768).read_to_end(&mut bytes).map(|_| bytes)
    });
    p.wait(Duration::from_secs(40))?;
    let bytes = read.join().map_err(|_| BROKEN)?.map_err(|_| BROKEN)?;
    serde_json::from_slice(&bytes).map_err(|_| "检查报告无效，请核对程序版本")
}

#[derive(Clone)]
struct Connection {
    addr: SocketAddr,
    input: SocketAddr,
    token: String,
    session: Option<String>,
}
impl Connection {
    fn from_locator(link: orange_sessions::background::Locator) -> Self {
        Self {
            addr: link.addr,
            input: link.addr,
            token: link.token,
            session: Some(link.session),
        }
    }
    fn call(&self, mut cmd: Value) -> Result<Value> {
        if !self.addr.ip().is_loopback() {
            return Err(BROKEN);
        }
        let mut socket = TcpStream::connect_timeout(&self.addr, Duration::from_millis(750))
            .map_err(|_| BROKEN)?;
        let take = matches!(
            cmd["command"].as_str(),
            Some("take_scene" | "preload_scene" | "arm_scene" | "replace_backup")
        );
        let reading = cmd["command"] == "show_card" && cmd["edit"]["read_aloud"].is_array();
        let snapshot = cmd["command"] == "snapshot";
        cmd["token"] = json!(self.token);
        cmd["session_id"] = json!(self.session);
        socket
            .set_write_timeout(Some(Duration::from_secs(2)))
            .map_err(|_| BROKEN)?;
        socket
            .set_read_timeout(Some(Duration::from_secs(if take {
                16
            } else if reading {
                4
            } else {
                2
            })))
            .map_err(|_| BROKEN)?;
        // Submit the approved script in one write, including larger lists
        // that would otherwise cause thousands of tiny TCP writes.
        let mut wire = serde_json::to_vec(&cmd).map_err(|_| BROKEN)?;
        wire.push(b'\n');
        socket.write_all(&wire).map_err(|_| BROKEN)?;
        let mut line = String::new();
        BufReader::new(socket.take(256 * 1024))
            .read_line(&mut line)
            .map_err(|_| BROKEN)?;
        let reply: Value = serde_json::from_str(&line).map_err(|_| BROKEN)?;
        if let Some(error) = reply.get("error") {
            return Err(match error.as_str() {
                Some("programme segment not ready") => "交还段落尚未就绪，请等待或重新预备",
                Some("handoff changed" | "handoff pending" | "programme changed") => {
                    "主持权或节目单已改变，请核对本场状态"
                }
                Some("replay changed") => "回放缓存已变化，请核对时长后重试",
                Some("replay busy") => "正在另存上一段回放，请稍后再试",
                Some("replay not ready") => "还没有可保存的回放，请等待新的画面和声音",
                Some("replay writer unavailable") => "无法启动回放写入，请稍后重试",
                Some("recording part unavailable" | "invalid recording part") => {
                    "该分段已保留或已进入清理，请刷新录像列表"
                }
                Some("recording directory unavailable") => {
                    "续录目录不可用，请检查正在收尾的录像和新目录。"
                }
                Some("recording split changed" | "recording split unavailable") => {
                    "分段状态已变化，请核对当前录像文件"
                }
                Some("recording mark expired") => "录像画面时间已变化，请刷新后重新标记",
                Some("material question changed") => "资料问答、主持或场景已变化，请重新核对",
                Some("invalid answer sources") => "指定资料与本场审核版本不符，请重新核对",
                Some("audio input already active") => "该音频设备已经接入本场",
                Some("monitor active") => "请先关闭节目监听再切换系统声音",
                Some("clean encoder failed") => "净版录像编码器已停止，请先核对本场状态",
                Some("recording view changed") => "本场录像方式与画幅已固定，请核对录像设置",
                Some("recording segment changed" | "recording changed" | "recording inactive") => {
                    "录像分段或状态已改变，请重新核对"
                }
                Some("invalid recording mark") => "请检查标记备注和本场标记数量",
                Some("recording history unavailable") => "本场历史记录不可用或繁忙，标记未保存",
                Some("recording mark changed") => "标记状态已变化，请查看最新标记",
                Some("retry changed") => "这次重试等待已结束，请核对当前连接",
                Some("reconnect changed") => "本路连接已变化，请刷新后重新确认",
                Some("mixed publication schedule") => "请分别安排定时开推和定时停推",
                Some("publication target reserved") => "目标已有定时安排，请先核对对应线路",
                Some("invalid publication window") => "请核对开推和停推时刻，停推必须晚于开推",
                Some("invalid publication clock") => "请重新选择未来 24 小时内的推流时刻",
                Some("publication review required" | "publish selection changed") => {
                    "节目、线路或确认时限已变化，请重新核对推流目标"
                }
                Some("audio input unavailable" | "invalid audio input") => {
                    "新音频设备不可用，请重新选择"
                }
                Some("playlist active") => "轮播中，请先停止轮播再手动切场",
                Some("playlist changed" | "playlist unavailable") => {
                    "轮播或当前场景已改变，请重新核对"
                }
                Some("capture cover changed" | "capture cover unavailable") => {
                    "采集遮挡状态已变化，请核对后重试"
                }
                Some("invalid playlist") => "轮播列表无效，请核对图层、角色和转场",
                Some("invalid scene text") => "无法生成新文字，请检查字数、行数和字体支持",
                Some("scene text changed" | "scene text unavailable") => {
                    "播出文字或场景已变化，请核对节目监看后重试"
                }
                Some("backup changed" | "backup unavailable") => {
                    "备用录音或播报状态已改变，请核对本场设置"
                }
                Some("invalid backup audio" | "backup approval required") => {
                    "录音无效或未确认，请重新选择"
                }
                Some("caption layout changed" | "caption layout unavailable") => {
                    "本场字幕设置已变化或不可用，请刷新后核对"
                }
                Some("presenter gesture changed" | "presenter gesture unavailable") => {
                    "形象或动作已改变，请核对当前播出状态"
                }
                Some("media cue retiring") => "上一次素材定位仍在关闭，请稍后再试",
                Some("media changed" | "media cue changed" | "media cue unavailable") => {
                    "定位或播出素材已改变，请重新核对"
                }
                Some("invalid media fade" | "media fade changed" | "media fade unavailable") => {
                    "素材音量或备用状态已变化，请核对后重试"
                }
                Some("invalid placement" | "placement changed" | "placement unavailable") => {
                    "现场布局已变化或不可调整，请重新核对"
                }
                Some("invalid layer mix" | "layer mix changed" | "layer mix unavailable") => {
                    "现场图层已变化或不可调整，请重新核对"
                }
                Some("slideshow changed" | "slideshow unavailable") => {
                    "图片轮播状态已变化，请核对后重试"
                }
                Some("scene timer changed") => "画面计时器或联动条件已变化，请核对后再试",
                Some("scene timer unavailable") => "当前节目不支持画面计时器控制",
                Some("automatic slideshow changed") => "图片轮播已结束或播放状态有变化，请重新核对",
                Some("automatic countdown changed") => "画面计时器已归零或更改，原场景保持不变",
                Some("automatic take changed") => "自动切场已变化，请核对当前场景和安排",
                Some("automatic take active") => "请先取消正在等待的自动切场",
                Some("automatic media changed") => {
                    "图层播放状态已变化，请核对循环、播放进度和媒体来源"
                }
                Some("preload changed") => "预载已过期或内容不匹配，原节目保持不变",
                Some("preloaded host unavailable") => "预载角色画面不可用，原节目保持不变",
                Some("mixer memory changed" | "linked mix unavailable") => {
                    "无法调用本场混音，请核对输入、预载和混音记忆"
                }
                Some("scene change pending") => "上一次预载或转场尚未结束",
                Some("invalid standby scene") => "备用素材不可用，原备用画面保持不变",
                Some("standby pending" | "standby changed") => "备用画面状态已变化，请核对本场输出",
                Some("preparation changed") => "本次预备已结束或已切换，未影响新的提问。",
                Some("dialogue context changed") => "问答记忆已变化，请在本轮结束后核对参考范围。",
                Some("conversation changed") => "对话状态已变化，未清空记忆。请在本轮结束后重试",
                Some("dictation expired") => "转写或请求已超时，未发给模型，请重新提问",
                Some("dictation changed" | "scene changed") => "场景或问答状态已变化，请核对后再试",
                Some("comment destination changed") => "选答的推流连接已变化，请重新选择评论",
                Some(
                    "stale answer"
                    | "answer not awaiting review"
                    | "review already committed"
                    | "draft no longer pending",
                ) => "审核已超时或状态已变化，请核对当前回答",
                Some("voice busy" | "selection is stale or voice busy") => {
                    "正在处理另一轮问答，请等待或先打断角色"
                }
                Some(
                    "silence watch changed" | "silence watch unavailable" | "invalid silence watch",
                ) => "无声提醒状态已变化，请核对最新电平后重试",
                Some(
                    "picture watch changed" | "picture watch unavailable" | "invalid picture watch",
                ) => "画面提醒状态已变化，请核对最新画面后重试",
                Some("input mute changed" | "input mute unavailable") => {
                    "设备、混音或备用状态已变化，请重新核对输入静音。"
                }
                Some("question input busy") => "正在保护提问收音，请等本次提问结束后再操作。",
                Some("question input unavailable") => {
                    "节目状态已变化，未能锁定提问输入，请核对后重试。"
                }
                Some("mix changed") => "节目混音已变化，请刷新后重试",
                Some("invalid scene narration") => "请核对朗读项目、主持形象与本场控制状态",
                Some("invalid playlist card") => "随场信息卡无效，请核对延时、显示时长和已保存卡组",
                Some("playlist card changed") => "随场卡片已有变化，请查看当前节目",
                Some("invalid card narration") => "请使用无主持人的本机场景，重新核对公告朗读授权",
                Some("card voice too long") => {
                    "朗读超出信息卡显示时长或整组语音超过两分钟，请延长显示时间或缩短正文"
                }
                Some("card voice unavailable") => {
                    "无法合成信息卡语音，请检查本机普通话音色或取消朗读"
                }
                Some("invalid card") => "信息卡无法排版，请检查文字或字体",
                Some("card changed" | "card source changed" | "card unavailable") => {
                    "场景、来源或信息卡状态已变化，请刷新后重新核对"
                }
                Some("invalid recording window") => "录制时段无效或已过，请重新选择起止时间",
                Some("recording start changed" | "recording start unavailable") => {
                    "开录安排已变化或不可用，请核对最新状态"
                }
                Some("recording timer changed" | "recording timer unavailable") => {
                    "停录定时已变化或不可用，请核对录像状态"
                }
                Some("end timer changed") => "定时结束设置已变化或已到时，请核对本场",
                _ => "操作未生效，请核对当前场景、来源和节目状态后重试",
            });
        }
        if snapshot && reply["session_id"].as_str() != self.session.as_deref() {
            return Err("节目身份已变化");
        }
        Ok(reply)
    }
}
fn connect(p: &mut Process, config: &Value) -> Result<Connection> {
    let stdout = p.0.stdout.take().ok_or(CLOSED)?;
    let (tx, rx) = mpsc::sync_channel(1);
    // Drain bounded status events for the full lifetime of the child.
    thread::spawn(move || {
        let mut lines = BufReader::new(stdout);
        loop {
            let mut line = String::new();
            if !matches!(lines.by_ref().take(512*1024).read_line(&mut line),Ok(n) if n>0) {
                return;
            }
            if let Ok(v) = serde_json::from_str::<Value>(&line)
                && let Some(addr) = v["control"]
                    .as_str()
                    .and_then(|s| s.parse::<SocketAddr>().ok())
                && addr.ip().is_loopback()
                && let Some(input) = v["listening"]
                    .as_str()
                    .and_then(|s| s.parse::<SocketAddr>().ok())
                    .filter(|s| s.ip().is_loopback() && s.port() != 0 && *s != addr)
            {
                let _ = tx.try_send((addr, input));
            }
        }
    });
    send(&mut p.0, config)?;
    let (addr, input) = rx
        .recv_timeout(Duration::from_secs(25))
        .map_err(|_| "媒体进程未就绪，请查看本场目录与权限")?;
    Ok(Connection {
        addr,
        input,
        token: config["control_token"].as_str().ok_or(BROKEN)?.to_owned(),
        session: config["session"]["id"].as_str().map(str::to_owned),
    })
}

#[derive(Default, Clone)]
pub(crate) struct State {
    input: Option<SocketAddr>,
    preview: Option<Canvas>,
    compare: Option<orange_program::monitor_feed::Tap>,
    pub snapshot: Value,
    pub handing_off: bool,
    pub detached: bool,
    pub timer_ended: bool,
    pub playlist_ended: bool,
    received: Option<Instant>,
    operator: Option<Connection>,
    mute_input: Option<orange_program::mix::input_mute::Input>,
    sending_mute: bool,
    pub loading_slot: Option<String>,
    pub note: Option<&'static str>,
    pub result: Option<Result<()>>,
}
impl State {
    fn mark_end(&mut self, reason: &str) -> bool {
        self.timer_ended = reason == "timer_stop";
        self.playlist_ended = reason == "playlist_stop";
        self.timer_ended || self.playlist_ended
    }
    pub(super) fn age(&self) -> Duration {
        self.received.map(|v| v.elapsed()).unwrap_or_default()
    }
    pub fn stale(&self) -> bool {
        self.received
            .is_some_and(|received| received.elapsed() > Duration::from_secs(3))
    }
}
/// As long as the recorder owns this sender, the control thread keeps
/// the worker-side interlock in place. Closing it cannot unmute a source.
pub(in crate::production) struct QuestionHold {
    pub ticket: u64,
    pub(super) _until_done: mpsc::Sender<()>,
}
pub(in crate::production) struct Admission {
    pub generation: u64,
    pub hold: Option<QuestionHold>,
}
pub(in crate::production) struct Protection {
    pub gate: u64,
    pub interrupt: bool,
}
/// Voice interruption bypasses the normal command queue and scene preload.
/// Both surfaces bind an authenticated connection to this broadcast.
pub(crate) enum QuestionChannel<'a> {
    Studio(&'a Run),
    #[cfg(windows)]
    Room {
        addr: SocketAddr,
        token: &'a str,
        session: &'a str,
    },
}

impl QuestionChannel<'_> {
    pub(in crate::production) fn begin_question(
        self,
        revision: u64,
        scene: u64,
        generation: u64,
        renderer_pid: Option<u32>,
        protection: Option<Protection>,
    ) -> Result<mpsc::Receiver<Result<Admission>>> {
        let (connection, wake) = match self {
            Self::Studio(run) => {
                if run.stopping() {
                    return Err(CLOSED);
                }
                let connection = run.shared.lock().unwrap().operator.clone().ok_or(BROKEN)?;
                (connection, Some(run.commands.clone()))
            }
            #[cfg(windows)]
            Self::Room {
                addr,
                token,
                session,
            } => {
                let connection = Connection {
                    addr,
                    input: addr,
                    token: token.to_owned(),
                    session: Some(session.to_owned()),
                };
                (connection, None)
            }
        };
        let (tx, rx) = mpsc::channel();
        let request = move || {
            let interrupt = protection.as_ref().is_none_or(|p| p.interrupt);
            let mut command = json!({
                "command":"begin_question",
                "scene_version":scene,
                "generation":generation,
                "host_revision":revision
            });
            if let Some(pid) = renderer_pid {
                command["renderer_pid"] = pid.into();
            }
            if let Some(p) = &protection {
                command["command"] = "protect_question".into();
                command["standby_revision"] = p.gate.into();
                command["interrupt"] = p.interrupt.into();
            }
            let (until_done, closed) = mpsc::channel::<()>();
            let reply = connection.call(command).and_then(|reply| {
                let next = reply["generation"].as_u64().ok_or("缺少主持状态")?;
                let expected_generation = if interrupt {
                    next > generation
                } else {
                    next == generation
                };
                if reply["interrupted"] != interrupt || !expected_generation {
                    return Err("主持状态已变化");
                }
                let hold = if protection.is_some() {
                    let ticket = reply["question_ticket"]
                        .as_u64()
                        .filter(|&n| n > 0)
                        .ok_or("未收到节目静音回执")?;
                    Some(QuestionHold {
                        ticket,
                        _until_done: until_done,
                    })
                } else {
                    None
                };
                Ok(Admission {
                    generation: next,
                    hold,
                })
            });
            let ticket = if let Ok(receipt) = &reply {
                if let Some(wake) = &wake {
                    let _ = wake.try_send(Request::AwaitSilence(receipt.generation));
                }
                receipt.hold.as_ref().map(|q| q.ticket)
            } else {
                None
            };
            let _ = tx.send(reply);
            if let Some(ticket) = ticket {
                // An abandoned receiver drops the hold even when the operator
                // released F8 before the worker acknowledged the request.
                let _ = closed.recv_timeout(Duration::from_secs(45));
                let _ = connection.call(json!({"command":"finish_question_input","ticket":ticket}));
                if let Some(wake) = &wake {
                    let _ = wake.try_send(Request::WakeMute);
                }
            }
        };
        thread::Builder::new()
            .name("studio-question".into())
            .spawn(request)
            .map_err(|_| "无法发出语音提问请求")?;
        Ok(rx)
    }
}

enum Request {
    WakeMute,
    Background(bool),
    Command(Value),
    AwaitSilence(u64),
}
pub(crate) struct Run {
    input_key: Option<String>,
    shared: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    commands: mpsc::SyncSender<Request>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Run {
    /// The diagnostic has exactly one window from its own process. It cannot
    /// create a journal, local recording, external destination or audio track.
    pub(crate) fn probe(
        exe: PathBuf,
        token: &str,
        target: &Target,
        ctx: egui::Context,
    ) -> Result<Self> {
        let pid = match target {
            Target::Window { process, .. } => *process,
            #[cfg(target_os = "macos")]
            Target::MacWindow { pid, .. } => *pid,
            _ => return Err("自检只允许测试窗口"),
        };
        if pid != std::process::id() || !target.valid() {
            return Err("自检窗口身份不符");
        }
        let mut scene = Scene::new(1, "采集自检".into());
        scene.add(Input::Capture {
            source: Kind::Window,
            target: Some(target.clone()),
            standby_on_loss: false,
            stretch: true,
        })?;
        let config = json!({"scene":scene,"captures":scene.bindings(),"control_token":token,
            "listen":"127.0.0.1:0","app":"probe","stream_key":"window-test","destinations":[]});
        Self::launch(exe, config, ctx, true)
    }
    pub fn start(exe: PathBuf, config: Value, ctx: egui::Context) -> Result<Self> {
        if config["session"]["id"].as_str().is_none() {
            return Err("缺少播出身份");
        }
        Self::launch(exe, config, ctx, false)
    }
    fn launch(exe: PathBuf, config: Value, ctx: egui::Context, probe: bool) -> Result<Self> {
        // The local publisher key is never part of an operator snapshot,
        // session identifier, diagnostic record or scene export.
        let input_key = if !probe && config["app"] == "live" && config["scene"].is_null() {
            Some(config["stream_key"].as_str().ok_or(BROKEN)?.to_owned())
        } else {
            None
        };
        let shared = Arc::new(Mutex::new(State::default()));
        let state = shared.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let quit = stop.clone();
        let (commands, rx) = mpsc::sync_channel(4);
        let thread = thread::Builder::new()
            .name("studio-output".into())
            .spawn(move || {
                let result = manage(&exe, &config, &ctx, &state, &quit, rx, probe);
                {
                    let mut view = state.lock().unwrap();
                    view.handing_off = false;
                    view.result = Some(result);
                }
                ctx.request_repaint();
            })
            .map_err(|_| "无法启动输出线程")?;
        Ok(Self {
            input_key,
            shared,
            stop,
            commands,
            thread: Some(thread),
        })
    }
    pub(super) fn background_state(&self) -> (bool, bool, Option<&'static str>) {
        let view = self.shared.lock().unwrap();
        (
            view.handing_off && !self.thread.as_ref().is_some_and(|t| t.is_finished()),
            view.detached,
            view.note,
        )
    }
    pub(super) fn detach(&self, host: bool) -> Result<()> {
        let mut state = self.shared.lock().unwrap();
        if self.stopping()
            || state.detached
            || state.sending_mute
            || state.mute_input.is_some()
            || state.handing_off
            || state.result.is_some()
            || state.received.is_none()
            || state.stale()
        {
            return Err("请等待本场状态就绪后再试");
        }
        self.commands
            .try_send(Request::Background(host))
            .map_err(|_| "控制请求繁忙，请稍后重试")?;
        state.handing_off = true;
        state.note = None;
        Ok(())
    }
    pub(super) fn input(&self) -> Option<(SocketAddr, &str)> {
        let key = self.input_key.as_deref()?;
        let state = self.shared.lock().ok()?;
        if self.stopping() || state.stale() || state.result.is_some() {
            return None;
        }
        Some((state.input?, key))
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn listener(&self, session: &str) -> Option<(SocketAddr, String)> {
        let state = self.shared.lock().ok()?;
        let endpoint = state.operator.as_ref()?;
        if self.stopping()
            || state.stale()
            || state.result.is_some()
            || endpoint.session.as_deref() != Some(session)
            || state.snapshot["session_id"] != session
            || state.snapshot["source"] != "publishing"
        {
            return None;
        }
        Some((endpoint.addr, endpoint.token.clone()))
    }
    pub fn preview(&self, canvas: Option<Canvas>) {
        self.preview_pair(canvas, None);
    }
    pub fn preview_pair(
        &self,
        canvas: Option<Canvas>,
        compare: Option<orange_program::monitor_feed::Tap>,
    ) {
        let mut view = self.shared.lock().unwrap();
        view.preview = canvas;
        view.compare = compare;
    }
    pub(super) fn covered(&self) -> bool {
        self.shared.lock().unwrap().snapshot["standby"]["active"] == true
    }
    pub fn state(&self) -> State {
        let mut view = self.shared.lock().unwrap().clone();
        if (view.sending_mute || view.mute_input.is_some())
            && view.snapshot["mix"]["input_mute"].is_object()
        {
            view.snapshot["mix"]["input_mute"]["pending"] = true.into();
        }
        // Time spent in the cached snapshot counts toward the same window
        // as time since the worker last sent media. Age the copy only.
        if let Some(at) = view.received
            && let Some(outputs) = view
                .snapshot
                .get_mut("destinations")
                .and_then(Value::as_array_mut)
        {
            let elapsed = at.elapsed().as_millis() as u64;
            for output in outputs {
                if let Some(age) = output["progress_age_ms"].as_u64() {
                    output["progress_age_ms"] = age.saturating_add(elapsed).into();
                }
                if let Some(tracks) = output.get_mut("tracks") {
                    for field in ["elapsed_ms", "video_age_ms", "audio_age_ms"] {
                        if let Some(age) = tracks[field].as_u64() {
                            tracks[field] = age.saturating_add(elapsed).into();
                        }
                    }
                }
                if let Some(left) = output["retry_in_ms"].as_u64() {
                    output["retry_in_ms"] = left.saturating_sub(elapsed).into();
                }
            }
        }
        if view.result.is_none() && self.thread.as_ref().is_some_and(|t| t.is_finished()) {
            view.result = Some(Err(CLOSED));
        }
        view
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }
    pub fn stop_and_wait(mut self) -> Result<()> {
        self.stop();
        if let Some(worker) = self.thread.take() {
            worker.join().map_err(|_| CLOSED)?;
        }
        self.state().result.ok_or(CLOSED)?
    }
    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
    // A takeover never waits behind a scene load, a normal command or a
    // full queue. The same session token is bound inside Connection::call.
    pub(super) fn handoff(
        &self,
        expected: u64,
        human: bool,
        target: Option<crate::programme::handback::Target>,
    ) -> Result<mpsc::Receiver<Result<()>>> {
        if self.stopping() {
            return Err(CLOSED);
        }
        let connection = self.shared.lock().unwrap().operator.clone().ok_or(BROKEN)?;
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("studio-handoff".into())
            .spawn(move || {
                let command = match target {
                    Some(t) => t.command(expected),
                    None => json!({"command":"set_handoff","expected":expected,"human":human}),
                };
                let result = connection.call(command).and_then(|ack| {
                    if ack["human"] == human && ack["revision"].as_u64() == expected.checked_add(1)
                    {
                        Ok(())
                    } else {
                        Err("主持权已改变，请核对节目状态")
                    }
                });
                let _ = tx.send(result);
            })
            .map_err(|_| "无法启动主持交接")?;
        Ok(rx)
    }
    #[cfg(test)]
    pub(super) fn fixture_command(&self, cmd: Value) -> Result<Value> {
        let connection = self.shared.lock().unwrap().operator.clone().ok_or(BROKEN)?;
        connection.call(cmd)
    }
    pub(super) fn preload(&self, id: &str, cmd: Value) -> bool {
        let mut state = self.shared.lock().unwrap();
        if state.loading_slot.is_some() || !self.try_command(cmd) {
            return false;
        }
        state.loading_slot = Some(id.to_owned());
        state.note = None;
        true
    }
    pub(super) fn try_command(&self, cmd: Value) -> bool {
        !self.stopping() && self.commands.try_send(Request::Command(cmd)).is_ok()
    }
    /// A mute has its own slot so a full editor queue cannot discard it.
    pub fn mute_input(&self, input: orange_program::mix::input_mute::Input) {
        let mut state = self.shared.lock().unwrap();
        if state.handing_off || state.detached || self.stopping() {
            return;
        }
        let wake = state.mute_input.is_none();
        state.mute_input = Some(match state.mute_input {
            Some(old) if input != old => orange_program::mix::input_mute::Input::Both,
            _ => input,
        });
        // Interrupt the idle snapshot wait. A full command channel already
        // wakes the loop, which always drains the mute slot first.
        if wake {
            let _ = self.commands.try_send(Request::WakeMute);
        }
    }
    pub fn send(&self, cmd: Value) {
        if !self.try_command(cmd) {
            self.shared.lock().unwrap().note = Some("控制请求繁忙，请稍后再试");
        }
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        self.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
fn manage(
    exe: &Path,
    config: &Value,
    ctx: &egui::Context,
    state: &Mutex<State>,
    stop: &AtomicBool,
    commands: mpsc::Receiver<Request>,
    probe: bool,
) -> Result<()> {
    if !probe && !inspect(exe, config)?.ready() {
        return Err("启动前复检未通过，请重新检查来源与录像目录");
    }
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let mut p = Process::owned(
        command(exe)
            .arg("--studio-output")
            .spawn()
            .map_err(|_| CLOSED)?,
    );
    let connection = connect(&mut p, config)?;
    state.lock().unwrap().input = Some(connection.input);
    if !probe && config["app"] == "studio" && config["scene"].is_object() {
        state.lock().unwrap().operator = Some(connection.clone());
    }
    ControlLoop {
        process: Some(p),
        connection,
        probe,
        record_only: config["destinations"] == json!([]),
        root: config["session"]["room_id"]
            .as_i64()
            .and_then(|room| Some((studio_dir()?, room))),
    }
    .run(ctx, state, stop, commands)
}

fn studio_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(root) = std::env::var_os("ORANGE_OUTPUT_TEST_HOME") {
        return Some(PathBuf::from(root).join(if cfg!(target_os = "macos") {
            "Library/Application Support/Orange Streaming/SceneStudio"
        } else {
            "Orange Streaming/SceneStudio"
        }));
    }
    orange_sessions::user_data()
        .ok()
        .map(|v| v.join("SceneStudio"))
}

struct ControlLoop {
    process: Option<Process>,
    connection: Connection,
    probe: bool,
    record_only: bool,
    root: Option<(PathBuf, i64)>,
}
// A scene request runs on its own socket. The snapshot can already show
// its effect when the command acknowledgement is still on the way back.
// Never let a stale busy flag reject an already completed request.
type Preparation = (bool, Option<&'static str>);

fn collect_preparation(
    state: &Mutex<State>,
    ready: &mpsc::Receiver<Preparation>,
    taking: &mut bool,
    grace: Duration,
) -> Option<&'static str> {
    if !*taking {
        return None;
    }
    // Only an explicit request to leave the studio permits a bounded wait.
    // Do not hold the shared state lock while waiting.
    let (was_preload, note) = ready.recv_timeout(grace).ok()?;
    *taking = false;
    let mut view = state.lock().unwrap();
    if was_preload {
        view.loading_slot = None;
    }
    view.note = note;
    note
}

#[cfg(test)]
#[test]
fn background_request_observes_the_ack_after_an_armed_snapshot() {
    let (tx, rx) = mpsc::channel();
    let state = Mutex::new(State {
        loading_slot: Some("armed".into()),
        ..Default::default()
    });
    let mut taking = true;
    collect_preparation(&state, &rx, &mut taking, Duration::ZERO);
    assert!(taking);
    assert!(state.lock().unwrap().loading_slot.is_some());
    // The snapshot was published between these polls. An unresolved
    // preparation still blocks detachment.
    collect_preparation(&state, &rx, &mut taking, Duration::from_millis(1));
    assert!(taking);
    tx.send((true, None)).unwrap();
    assert_eq!(
        collect_preparation(&state, &rx, &mut taking, Duration::from_millis(80)),
        None
    );
    assert!(!taking);
    assert!(state.lock().unwrap().loading_slot.is_none());
    taking = true;
    tx.send((false, Some("load failed"))).unwrap();
    assert_eq!(
        collect_preparation(&state, &rx, &mut taking, Duration::ZERO),
        Some("load failed")
    );
    assert!(!taking);
    assert_eq!(state.lock().unwrap().note, Some("load failed"));
}

impl ControlLoop {
    fn run(
        self,
        ctx: &egui::Context,
        state: &Mutex<State>,
        stop: &AtomicBool,
        commands: mpsc::Receiver<Request>,
    ) -> Result<()> {
        let Self {
            mut process,
            connection,
            probe,
            record_only,
            root,
        } = self;
        let attached = process.is_none();
        // An automatic stop can close the control socket before the next
        // snapshot. Require a clean journal entry for this exact session,
        // even when the final time or end condition appears to have arrived.
        let confirmed_end = || {
            let (Some((dir, room)), Some(id)) = (root.as_ref(), connection.session.as_deref())
            else {
                return false;
            };
            let Ok(Some(reason)) = orange_sessions::background::clean_reason(dir, *room, id) else {
                return false;
            };
            state.lock().unwrap().mark_end(&reason) || attached
        };
        let mut last_good = Instant::now();
        let mut command: Option<Value> = None;
        let mut awaiting: Option<(u64, Instant)> = None;
        let mut taking = false;
        let (prepared, ready) = mpsc::channel();
        let mut result = Ok(());
        while !stop.load(Ordering::Acquire) {
            if let Some(p) = process.as_mut()
                && let Some(exit) = p.0.try_wait().map_err(|_| CLOSED)?
            {
                return if exit.success() && confirmed_end() {
                    Ok(())
                } else {
                    Err(CLOSED)
                };
            }
            collect_preparation(state, &ready, &mut taking, Duration::ZERO);
            let mute = {
                let mut shared = state.lock().unwrap();
                let next = shared.mute_input.take();
                if next.is_some() {
                    shared.sending_mute = true;
                }
                next
            };
            if let Some(input) = mute {
                // A queued release was confirmed before this mute.
                if command
                    .as_ref()
                    .is_some_and(|c| c["command"] == "input_mute" && c["edit"]["action"] != "mute")
                {
                    command = None;
                }
                let edit = orange_program::mix::input_mute::Edit::Mute { input };
                if connection
                    .call(json!({"command":"input_mute","edit":edit}))
                    .is_err()
                {
                    state.lock().unwrap().note =
                        Some("未能确认输入静音，请核对状态，必要时使用 F6 遮挡。");
                }
            }
            if let Some(cmd) = command.take() {
                if matches!(
                    cmd["command"].as_str(),
                    Some("take_scene" | "preload_scene" | "arm_scene" | "replace_backup")
                ) {
                    // Loading a large clip must not block an emergency cover, an
                    // input disconnect or a shutdown on the operator channel.
                    let preload =
                        cmd["command"] == "preload_scene" || cmd["command"] == "arm_scene";
                    if taking {
                        let mut view = state.lock().unwrap();
                        if preload {
                            view.loading_slot = None;
                        }
                        view.note = Some("上一场景仍在准备");
                    } else {
                        let connection = connection.clone();
                        let tx = prepared.clone();
                        thread::Builder::new()
                            .name("studio-take".into())
                            .spawn(move || {
                                let _ = tx.send((preload, connection.call(cmd).err()));
                            })
                            .map_err(|_| "无法准备下一场景")?;
                        taking = true;
                    }
                } else {
                    let note = connection.call(cmd).err();
                    state.lock().unwrap().note = note;
                }
            }
            let (canvas, compare) = if probe {
                (Some(Canvas::Landscape), None)
            } else {
                let shared = state.lock().unwrap();
                (shared.preview, shared.compare)
            };
            let mut snapshot =
                json!({"command":"snapshot","preview":canvas.is_some(),"canvas":canvas});
            if let Some(tap) = compare {
                snapshot["compare"] = json!(tap);
            }
            match connection.call(snapshot) {
                Ok(snapshot) => {
                    last_good = Instant::now();
                    let failed = snapshot["source"] == "failed";
                    let recording_failed =
                        snapshot["recording"]["state"] == "failed" && record_only;
                    {
                        let mut guard = state.lock().unwrap();
                        if let Some((id, _)) = awaiting
                            && (snapshot["cue"]["generation"]
                                .as_u64()
                                .is_some_and(|n| n > id)
                                || (snapshot["cue"]["generation"] == id
                                    && snapshot["cue"]["silenced"] == true))
                        {
                            awaiting = None;
                        }
                        guard.sending_mute = false;
                        guard.snapshot = snapshot;
                        guard.received = Some(last_good);
                    }
                    if failed || recording_failed {
                        result = Err(if failed {
                            "节目画面或编码器中断"
                        } else {
                            "录像中断，请检查磁盘和录像文件"
                        });
                        break;
                    }
                }
                Err(_) if attached && confirmed_end() => return Ok(()),
                Err(_) if last_good.elapsed() < Duration::from_secs(6) => {}
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
            ctx.request_repaint();
            let fast = awaiting.is_some_and(|(_, at)| at.elapsed() < Duration::from_secs(1));
            match commands.recv_timeout(Duration::from_millis(if fast { 25 } else { 260 })) {
                Ok(Request::Background(host)) => {
                    let failed =
                        collect_preparation(state, &ready, &mut taking, Duration::from_millis(80));
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    if failed.is_none()
                        && !taking
                        && connection
                            .call(json!({"command":"keep_studio","host_enabled":host}))
                            .is_ok_and(|r| {
                                r["background"] == true
                                    && r["session_id"].as_str() == connection.session.as_deref()
                            })
                    {
                        if let Some(child) = &mut process {
                            child.1 = true;
                        }
                        let mut view = state.lock().unwrap();
                        view.detached = true;
                        view.handing_off = false;
                        return Ok(());
                    }
                    let mut view = state.lock().unwrap();
                    view.handing_off = false;
                    view.note = failed.or(Some(if taking {
                        "正在切换场景，请稍后再试"
                    } else {
                        "未确认后台接管，请保留窗口并重试"
                    }));
                    ctx.request_repaint();
                }
                Ok(Request::WakeMute) => {}
                Ok(Request::Command(cmd)) => command = Some(cmd),
                Ok(Request::AwaitSilence(id)) => awaiting = Some((id, Instant::now())),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        if attached {
            // A controller outage must not terminate a previously detached show.
            let (root, _) = root.as_ref().ok_or(BROKEN)?;
            if result.is_err() && !stop.load(Ordering::Acquire) {
                if confirmed_end() {
                    return Ok(());
                }
                return result;
            }
            let _ = connection.call(json!({"command":"shutdown"}));
            let id = connection.session.as_deref().ok_or(BROKEN)?;
            let until = Instant::now() + Duration::from_secs(25);
            while Instant::now() < until {
                match orange_sessions::end_reason(root, id) {
                    Ok(Some(reason))
                        if matches!(
                            reason.as_str(),
                            "operator_stop" | "timer_stop" | "playlist_stop"
                        ) =>
                    {
                        state.lock().unwrap().mark_end(&reason);
                        return Ok(());
                    }
                    Ok(Some(_)) => return Err(CLOSED),
                    _ => thread::sleep(Duration::from_millis(100)),
                }
            }
            return Err("未确认后台结束，请重新连接并核对场次");
        }
        let mut p = process.ok_or(CLOSED)?;
        // Closing stdin is also a stop request in independent mode. The recorder
        // drains and seals the current segment before this process can be reused.
        if let Some(mut pipe) = p.0.stdin.take() {
            let _ = writeln!(pipe, "{{\"command\":\"shutdown\"}}");
        }
        p.wait(Duration::from_secs(25))
            .map_err(|_| "输出未正常结束，请检查最后一段录像")?;
        if result == Err(BROKEN) && confirmed_end() {
            return Ok(());
        }
        result
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TargetInfo {
    pub canvas: Option<Canvas>,
    pub platform: orange_program::output::Platform,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Brief {
    session_id: String,
    pub room: i64,
    pub host_enabled: bool,
    pub review_required: bool,
    input: SocketAddr,
    pub input_key: Option<String>,
    pub targets: Vec<TargetInfo>,
    pub recording_canvas: Option<Canvas>,
}
pub(super) struct Attachment {
    connection: Connection,
    root: PathBuf,
    snapshot: Value,
    pub brief: Brief,
    pub number: u64,
}
impl Attachment {
    pub fn discover(root: PathBuf, room: i64) -> Result<Option<Self>> {
        let Some((link, number)) = orange_sessions::background::find(&root, room)
            .map_err(|_| "房间资料正在使用或后台入口不可用")?
        else {
            return Ok(None);
        };
        let mut connection = Connection::from_locator(link);
        let brief: Brief =
            serde_json::from_value(connection.call(json!({"command":"resume_studio"}))?)
                .map_err(|_| BROKEN)?;
        if Some(&brief.session_id) != connection.session.as_ref()
            || brief.room != room
            || !brief.input.ip().is_loopback()
            || brief.input.port() == 0
            || brief.targets.len() > 16
            || brief
                .input_key
                .as_ref()
                .is_some_and(|v| v.len() != 32 || !v.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(BROKEN);
        }
        connection.input = brief.input;
        let snapshot = connection.call(json!({"command":"snapshot","preview":false}))?;
        let number = number.max(snapshot["cue"]["comment"]["number"].as_u64().unwrap_or(0));
        Ok(Some(Self {
            connection,
            root,
            snapshot,
            brief,
            number,
        }))
    }
    pub fn token(&self) -> String {
        self.connection.token.clone()
    }
    pub fn attach(self, ctx: egui::Context) -> Result<Run> {
        let loopback = self.brief.input_key.is_some();
        let shared = Arc::new(Mutex::new(State {
            input: Some(self.connection.input),
            operator: (!loopback).then(|| self.connection.clone()),
            snapshot: self.snapshot,
            received: Some(Instant::now()),
            ..Default::default()
        }));
        let state = shared.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let quit = stop.clone();
        let (commands, rx) = mpsc::sync_channel(4);
        let control = ControlLoop {
            process: None,
            connection: self.connection,
            root: Some((self.root, self.brief.room)),
            probe: false,
            record_only: self.brief.targets.is_empty(),
        };
        let thread = thread::Builder::new()
            .name("studio-rejoin".into())
            .spawn(move || {
                let result = control.run(&ctx, &state, &quit, rx);
                {
                    let mut view = state.lock().unwrap();
                    view.handing_off = false;
                    view.result = Some(result);
                }
                ctx.request_repaint();
            })
            .map_err(|_| "无法启动后台控制线程")?;
        Ok(Run {
            input_key: self.brief.input_key,
            shared,
            stop,
            commands,
            thread: Some(thread),
        })
    }
}

#[cfg(test)]
pub(super) fn release_owner(exe: &Path, config: &Value) -> Result<()> {
    lose_process(exe, config, false)
}
#[cfg(test)]
pub(super) fn lose_process(exe: &Path, config: &Value, interrupt: bool) -> Result<()> {
    let mut p = Process::owned(
        command(exe)
            .arg("--studio-output")
            .spawn()
            .map_err(|_| CLOSED)?,
    );
    let api = connect(&mut p, config)?;
    let start = Instant::now();
    loop {
        let state = api.call(json!({"command":"snapshot"}))?;
        if state["recording"]["duration_ms"].as_u64().unwrap_or(0) > 2100 {
            if interrupt {
                let path = Path::new(state["recording"]["path"].as_str().ok_or("no path")?);
                let inspect = orange_program::recording::recovery::inspect(path);
                assert!(inspect.is_err(), "live recording accessible for recovery");
                assert!(state["recording"]["free_bytes"].as_u64().is_some());
                assert_eq!(config["destinations"], json!([]));
                assert!(path.starts_with(Path::new(
                    &std::env::var_os("ORANGE_OUTPUT_TEST_HOME").unwrap()
                )));
                p.0.kill()
                    .map_err(|_| "unable to interrupt isolated recorder")?;
                assert!(!p.0.wait().map_err(|_| CLOSED)?.success());
                return Ok(());
            }
            break;
        }
        if start.elapsed() > Duration::from_secs(20) {
            return Err("recording did not start");
        }
        thread::sleep(Duration::from_millis(100));
    }
    // Simulate a disappearing UI. No shutdown command is sent.
    drop(p.0.stdin.take());
    p.wait(Duration::from_secs(15))
}

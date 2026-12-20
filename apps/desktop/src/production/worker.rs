//! Only the explicitly started independent studio follows its input pipe.
//! The original Windows room manager can still reattach to a live worker.
pub(crate) mod audio_check;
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
struct Process(Child);
impl Process {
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
        self.0.stdin.take();
        if self.wait(Duration::from_secs(5)).is_err() && matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
pub(super) fn encoders(exe: &Path) -> Result<Vec<orange_program::video::Encoder>> {
    let mut p = Process(command(exe).arg("--encoders").spawn().map_err(|_| CLOSED)?);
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
    let mut p = Process(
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
    fn call(&self, mut cmd: Value) -> Result<Value> {
        if !self.addr.ip().is_loopback() {
            return Err(BROKEN);
        }
        let mut socket = TcpStream::connect_timeout(&self.addr, Duration::from_millis(750))
            .map_err(|_| BROKEN)?;
        let take = cmd["command"] == "take_scene" || cmd["command"] == "replace_backup";
        let snapshot = cmd["command"] == "snapshot";
        cmd["token"] = json!(self.token);
        cmd["session_id"] = json!(self.session);
        socket
            .set_write_timeout(Some(Duration::from_secs(2)))
            .map_err(|_| BROKEN)?;
        socket
            .set_read_timeout(Some(Duration::from_secs(if take { 16 } else { 2 })))
            .map_err(|_| BROKEN)?;
        writeln!(socket, "{cmd}").map_err(|_| BROKEN)?;
        let mut line = String::new();
        BufReader::new(socket.take(256 * 1024))
            .read_line(&mut line)
            .map_err(|_| BROKEN)?;
        let reply: Value = serde_json::from_str(&line).map_err(|_| BROKEN)?;
        if let Some(error) = reply.get("error") {
            return Err(match error.as_str() {
                Some("audio input already active") => "该音频设备已经接入本场",
                Some("monitor active") => "请先关闭节目监听再切换系统声音",
                Some("audio input unavailable" | "invalid audio input") => {
                    "新音频设备不可用，请重新选择"
                }
                Some("invalid standby scene") => "备用素材不可用，原备用画面保持不变",
                Some("standby pending" | "standby changed") => "备用画面状态已变化，请核对本场输出",
                Some("conversation changed") => "对话状态已变化，未清空记忆。请在本轮结束后重试",
                Some("dictation expired") => "转写或请求已超时，未发给模型，请重新提问",
                Some("dictation changed" | "scene changed") => "场景或问答状态已变化，请核对后再试",
                Some("voice busy") => "正在处理另一轮问答，请等待或先打断角色",
                Some("mix changed") => "节目混音已变化，请刷新后重试",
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
    pub snapshot: Value,
    received: Option<Instant>,
    operator: Option<Connection>,
    pub note: Option<&'static str>,
    pub result: Option<Result<()>>,
}
impl State {
    pub fn stale(&self) -> bool {
        self.received
            .is_some_and(|received| received.elapsed() > Duration::from_secs(3))
    }
}
enum Request {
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
                state.lock().unwrap().result = Some(result);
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
        self.shared.lock().unwrap().preview = canvas;
    }
    pub(super) fn covered(&self) -> bool {
        self.shared.lock().unwrap().snapshot["standby"]["active"] == true
    }
    pub fn state(&self) -> State {
        let mut view = self.shared.lock().unwrap().clone();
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
    pub(super) fn handoff(&self, expected: u64, human: bool) -> Result<mpsc::Receiver<Result<()>>> {
        if self.stopping() {
            return Err(CLOSED);
        }
        let connection = self.shared.lock().unwrap().operator.clone().ok_or(BROKEN)?;
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("studio-handoff".into())
            .spawn(move || {
                let result = connection
                    .call(json!({"command":"set_handoff","expected":expected,"human":human}))
                    .and_then(|ack| {
                        if ack["human"] == human
                            && ack["revision"].as_u64() == expected.checked_add(1)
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
    /// Voice interruption bypasses the normal command queue and scene preload.
    pub(in crate::production) fn begin_question(
        &self,
        revision: u64,
        scene: u64,
        generation: u64,
    ) -> Result<mpsc::Receiver<Result<u64>>> {
        if self.stopping() {
            return Err(CLOSED);
        }
        let connection = self.shared.lock().unwrap().operator.clone().ok_or(BROKEN)?;
        let (tx, rx) = mpsc::channel();
        let wake = self.commands.clone();
        thread::Builder::new()
            .name("studio-voice-interrupt".into())
            .spawn(move || {
                let command = json!({
                    "command": "begin_question",
                    "scene_version": scene,
                    "generation": generation,
                    "host_revision": revision
                });
                let reply = connection.call(command).and_then(|reply| {
                    reply["generation"]
                        .as_u64()
                        .filter(|&n| n > generation && reply["interrupted"] == true)
                        .ok_or("主持状态已变化")
                });
                if let Ok(id) = reply {
                    // Wake the snapshot reader. Keep a single writer to prevent
                    // late snapshots from moving session state backwards.
                    let _ = wake.try_send(Request::AwaitSilence(id));
                }
                let _ = tx.send(reply);
            })
            .map_err(|_| "无法发出语音打断请求")?;
        Ok(rx)
    }
    #[cfg(all(windows, test))]
    pub(super) fn fixture_command(&self, cmd: Value) -> Result<Value> {
        let connection = self.shared.lock().unwrap().operator.clone().ok_or(BROKEN)?;
        connection.call(cmd)
    }
    pub(super) fn try_command(&self, cmd: Value) -> bool {
        !self.stopping() && self.commands.try_send(Request::Command(cmd)).is_ok()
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
    let mut p = Process(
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
    let mut last_good = Instant::now();
    let mut command: Option<Value> = None;
    let mut awaiting: Option<(u64, Instant)> = None;
    let mut taking = false;
    let (prepared, ready) = mpsc::channel();
    let mut result = Ok(());
    while !stop.load(Ordering::Acquire) {
        if p.0.try_wait().map_err(|_| CLOSED)?.is_some() {
            return Err(CLOSED);
        }
        if let Ok(note) = ready.try_recv() {
            state.lock().unwrap().note = note;
            taking = false;
        }
        if let Some(cmd) = command.take() {
            if cmd["command"] == "take_scene" || cmd["command"] == "replace_backup" {
                // Loading a large clip must not block an emergency cover, an
                // input disconnect or a shutdown on the operator channel.
                if taking {
                    state.lock().unwrap().note = Some("上一场景仍在准备");
                } else {
                    let connection = connection.clone();
                    let tx = prepared.clone();
                    thread::Builder::new()
                        .name("studio-take".into())
                        .spawn(move || {
                            let _ = tx.send(connection.call(cmd).err());
                        })
                        .map_err(|_| "无法准备下一场景")?;
                    taking = true;
                }
            } else {
                let note = connection.call(cmd).err();
                state.lock().unwrap().note = note;
            }
        }
        let canvas = if probe {
            Some(Canvas::Landscape)
        } else {
            state.lock().unwrap().preview
        };
        match connection
            .call(json!({"command":"snapshot","preview":canvas.is_some(),"canvas":canvas}))
        {
            Ok(snapshot) => {
                last_good = Instant::now();
                let failed = snapshot["source"] == "failed";
                let recording_failed = snapshot["recording"]["state"] == "failed"
                    && config["destinations"] == json!([]);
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
            Err(_) if last_good.elapsed() < Duration::from_secs(6) => {}
            Err(e) => {
                result = Err(e);
                break;
            }
        }
        ctx.request_repaint();
        let fast = awaiting.is_some_and(|(_, at)| at.elapsed() < Duration::from_secs(1));
        match commands.recv_timeout(Duration::from_millis(if fast { 25 } else { 260 })) {
            Ok(Request::Command(cmd)) => command = Some(cmd),
            Ok(Request::AwaitSilence(id)) => awaiting = Some((id, Instant::now())),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    // Closing stdin is also a stop request in independent mode. The recorder
    // drains and seals the current segment before this process can be reused.
    if let Some(mut pipe) = p.0.stdin.take() {
        let _ = writeln!(pipe, "{{\"command\":\"shutdown\"}}");
    }
    p.wait(Duration::from_secs(25))
        .map_err(|_| "输出未正常结束，请检查最后一段录像")?;
    result
}
#[cfg(test)]
pub(super) fn release_owner(exe: &Path, config: &Value) -> Result<()> {
    lose_process(exe, config, false)
}
#[cfg(test)]
pub(super) fn lose_process(exe: &Path, config: &Value, interrupt: bool) -> Result<()> {
    let mut p = Process(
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

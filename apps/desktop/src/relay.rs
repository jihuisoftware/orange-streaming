use crate::microphone::{Input, Microphone};
use crate::room::{Room, RoomStore};
use base64::Engine as _;
use eframe::egui;
use orange_program::canvas::Canvas;
use orange_sessions::Launch;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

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
use orange_program::output::Platform;
fn split_publish_url(raw: &str) -> Result<(String, String), &'static str> {
    let raw = raw.trim();
    if raw.contains('#') || raw.chars().any(char::is_whitespace) {
        return Err("完整推流地址包含无效字符");
    }
    let (path, query) = raw
        .split_once('?')
        .map_or((raw, None), |(p, q)| (p, Some(q)));
    let (server, key) = path.rsplit_once('/').ok_or("地址缺少流名")?;
    if key.is_empty() {
        return Err("地址缺少流名");
    }
    let server = orange_program::output::server_url(server, key)?.to_string();
    let key = query.map_or_else(|| key.into(), |q| format!("{key}?{q}"));
    Ok((server, key))
}

enum Action {
    ViewerCheck(orange_program::viewing::Check),
    Review(u64, Option<String>),
    Script(String, u64, Value),
    Ask(String, String, String),
    Inspect(Canvas),
    Start(Vec<(String, Target)>, Option<Box<NativeStart>>, Launch),
    Toggle(String, bool),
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

#[derive(Deserialize)]
struct Snapshot {
    #[serde(default)]
    rundown: Value,
    #[serde(default)]
    history: Value,
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    preview: Option<Picture>,
    source: String,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    programme: Value,
    #[serde(default)]
    cue: Value,
    source_error: Option<String>,
    destinations: Vec<Output>,
}
#[derive(Deserialize)]
struct Picture {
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
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    value["token"] = token.into();
    writeln!(socket, "{value}")?;
    let mut reply = String::new();
    BufReader::new(socket.take(128 * 1024)).read_line(&mut reply)?;
    let reply: Value =
        serde_json::from_str(&reply).map_err(|_| io::Error::other("无法验证媒体进程响应"))?;
    if let Some(error) = reply["error"].as_str() {
        return Err(io::Error::other(match error {
            "programme changed" => "节目播放位置已改变，请查看当前段后重试",
            "stale session" => "当前场次已更换，请刷新中控后重试",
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
        self.preview(Canvas::default())
    }
    fn preview(&self, canvas: Canvas) -> io::Result<Option<Snapshot>> {
        let mut cmd = json!({"command":"snapshot","preview":true});
        if canvas == Canvas::Portrait {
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
        native: Option<NativeStart>,
        session: Option<Launch>,
    ) -> io::Result<Option<Snapshot>> {
        if let Some(active) = self.inspect()? {
            return Ok(Some(active));
        }
        let dest: Vec<_> = targets
            .into_iter()
            .map(|(id, target)| json!({"id":id,"server":target.server,"stream_key":target.key,"platform":target.platform,"trust_anchor":target.trust_anchor,"canvas":native.as_ref().map(|_|target.canvas)}))
            .collect();
        let config = json!({"listen":self.input,"app":"live","stream_key":self.ingest_key,"native":native,"session":session,
            "control_listen":self.address,"control_token":self.token,"destinations":dest});
        let payload = serde_json::to_vec(&config)?;
        if payload.len() + 1 > 256 * 1024 {
            return Err(io::Error::other(
                "开播配置超过 256 KiB，请减少节目内容或资料数量",
            ));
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

    fn execute(&self, action: Action, expected: Option<String>) -> io::Result<Option<Snapshot>> {
        let stopping = matches!(action, Action::Stop);
        let mut message = match action {
            Action::ViewerCheck(check) => json!({"command":"viewer_check","check":check}),
            Action::Review(id, text) => json!({"command":"review","generation":id,"text":text}),
            Action::Script(id, revision, operation) => {
                json!({"command":"script","request_id":id,"revision":revision,"operation":operation})
            }
            Action::Inspect(canvas) => return self.preview(canvas),
            Action::Start(targets, native, spec) => {
                return self.start(targets, native.map(|source| *source), Some(spec));
            }
            Action::Ask(id, model, question) => {
                json!({"command":"ask","request_id":id,"model":model,"question":question})
            }
            Action::Speak(id, text) => json!({"command":"speak","request_id":id,"text":text}),
            Action::Interrupt => json!({"command":"interrupt"}),
            Action::Toggle(id, enabled) => {
                json!({"command":"set_enabled","id":id,"enabled":enabled})
            }
            Action::Stop => json!({"command":"shutdown"}),
        };
        if let Some(session) = expected {
            message["session_id"] = session.into();
        }
        request(self.address, &self.token, message)?;
        if stopping { Ok(None) } else { self.inspect() }
    }
}

pub struct Relay {
    viewer: crate::viewing::Editor,
    preview_canvas: Canvas,
    review_id: Option<u64>,
    review_text: String,
    input: SocketAddr,
    inspecting: bool,
    mic: Microphone,
    preview: Option<(u64, egui::TextureHandle)>,
    question: String,
    model: String,
    use_actor: bool,
    announce: String,
    inputs: [Target; 2],
    ingest_key: String,
    commands: mpsc::Sender<(Action, Option<String>)>,
    replies: mpsc::Receiver<io::Result<Option<Snapshot>>>,
    snapshot: Option<Snapshot>,
    busy: bool,
    last: Instant,
    error: String,
}

impl Relay {
    pub fn cancel_input(&mut self) {
        self.mic.cancel();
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
            ingest_key: ingest_key.clone(),
        };
        let (commands, jobs) = mpsc::channel();
        let (result, replies) = mpsc::channel();
        std::thread::spawn(move || {
            for (action, session) in jobs {
                if result.send(manager.execute(action, session)).is_err() {
                    break;
                }
            }
        });
        let mut relay = Self {
            preview_canvas: Canvas::default(),
            viewer: Default::default(),
            review_id: None,
            review_text: String::new(),
            input,
            inspecting: false,
            mic: Microphone::default(),
            preview: None,
            question: String::new(),
            model: rehearsal_model.to_owned(),
            use_actor: true,
            announce: String::new(),
            inputs: match store.saved_destinations()? {
                Some(data) => serde_json::from_slice(&data)?,
                None => Default::default(),
            },
            ingest_key,
            commands,
            replies,
            snapshot: None,
            busy: false,
            last: Instant::now(),
            error: String::new(),
        };
        relay.submit(Action::Inspect(Canvas::default()));
        Ok(relay)
    }

    fn submit(&mut self, action: Action) {
        self.inspecting = matches!(action, Action::Inspect(_));
        if !self.inspecting {
            self.error.clear();
        }
        let session = self.snapshot.as_ref().and_then(|s| s.session_id.clone());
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
    ) {
        self.mic.guard(ui.ctx());
        if let Ok(reply) = self.replies.try_recv() {
            self.busy = false;
            self.last = Instant::now();
            match reply {
                Ok(snapshot) => {
                    if let Some(s) = &snapshot
                        && !s
                            .destinations
                            .iter()
                            .any(|o| o.canvas == Some(self.preview_canvas))
                    {
                        self.preview_canvas = s
                            .destinations
                            .iter()
                            .find_map(|o| o.canvas)
                            .unwrap_or_default();
                    }
                    if let Some(pic) = snapshot.as_ref().and_then(|s| s.preview.as_ref()) {
                        if self.preview.as_ref().is_none_or(|(stamp, tex)| {
                            *stamp != pic.sample_48k
                                || tex.size()[0] != pic.canvas.size().0 as usize / 4
                        }) && let Ok(bytes) =
                            base64::engine::general_purpose::STANDARD.decode(&pic.jpeg)
                            && image::ImageReader::with_format(
                                std::io::Cursor::new(&bytes),
                                image::ImageFormat::Jpeg,
                            )
                            .into_dimensions()
                            .ok()
                                == Some((pic.canvas.size().0 / 4, pic.canvas.size().1 / 4))
                            && let Ok(img) = image::load_from_memory_with_format(
                                &bytes,
                                image::ImageFormat::Jpeg,
                            )
                        {
                            let rgb = img.into_rgb8();
                            let color = egui::ColorImage::from_rgb(
                                [rgb.width() as usize, rgb.height() as usize],
                                rgb.as_raw(),
                            );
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
                        self.review_id = None;
                        self.review_text.clear();
                        self.question.clear();
                        self.announce.clear();
                    }
                    self.snapshot = snapshot;
                }
                Err(e) => self.error = e.to_string(),
            }
        }
        let interval = if self.snapshot.as_ref().is_some_and(|s| s.mode == "native") {
            Duration::from_millis(220)
        } else {
            Duration::from_secs(2)
        };
        if !self.busy && self.last.elapsed() >= interval {
            self.submit(Action::Inspect(self.preview_canvas));
        }
        ui.ctx().request_repaint_after(if self.busy {
            Duration::from_millis(100)
        } else {
            interval
        });
        ui.heading("直播中控");
        ui.add_space(8.0);
        if self.snapshot.is_none() {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.use_actor, true, "当前角色");
                ui.selectable_value(&mut self.use_actor, false, "外部节目");
            });
            if self.use_actor {
                ui.label(format!("节目源：{actor_name} · 25 fps"));
                ui.label("开播后，后台会使用房间的开场词生成中文播报。");
            }
        }
        let native = self
            .snapshot
            .as_ref()
            .map_or(self.use_actor, |s| s.mode == "native");
        if !self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.source == "publishing" && native)
        {
            self.mic.cancel();
        }
        if !native {
            ui.label(
                "在 OBS 中选择自定义推流服务。启动接收后，即可把一路节目同时发送到选定目的地。",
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
            ui.label(match (snapshot.source.as_str(), native) {
                ("publishing", true) => "角色节目正在播出",
                ("publishing", false) => "正在接收节目",
                ("preparing", _) => "正在准备角色与编码器",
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
            let mut action = None;
            if native && snapshot.source == "publishing" {
                if let Some(segments) = snapshot.rundown["segments"].as_array() {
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
                        if snapshot
                            .destinations
                            .iter()
                            .any(|o| o.canvas == Some(canvas))
                        {
                            ui.selectable_value(&mut self.preview_canvas, canvas, canvas.label());
                        }
                    }
                });
                if let Some((_, tex)) = &self.preview {
                    ui.image((tex.id(), tex.size_vec2()));
                }
                if snapshot.programme["rendering"] == false {
                    ui.label("角色渲染暂时中断，正在发送备用画面。");
                }
                if let Some(frame) = snapshot.programme["frame"].as_u64() {
                    let timing = if let Some(fps) = snapshot.programme["actual_fps"].as_f64() {
                        format!(" · {fps:.1} fps")
                    } else {
                        String::new()
                    };
                    ui.label(format!("节目时长 {} 秒{timing}", frame / 25));
                }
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
                    && let Some(id) = snapshot.cue["generation"].as_u64()
                {
                    if self.review_id != Some(id) {
                        self.review_id = Some(id);
                        self.review_text = snapshot.cue["draft"].as_str().unwrap_or("").into();
                    }
                    ui.label("待审核回答");
                    ui.add(
                        egui::TextEdit::multiline(&mut self.review_text)
                            .desired_rows(3)
                            .char_limit(2000),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy && !self.review_text.trim().is_empty(),
                                egui::Button::new("批准并播出"),
                            )
                            .clicked()
                        {
                            action = Some(Action::Review(id, Some(self.review_text.trim().into())));
                        }
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("丢弃回答"))
                            .clicked()
                        {
                            action = Some(Action::Review(id, None));
                        }
                    });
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
                ui.strong("直播问答");
                ui.horizontal(|ui| {
                    ui.label("本机 Ollama 模型");
                    ui.add(egui::TextEdit::singleline(&mut self.model).char_limit(128));
                });
                let mut send = false;
                match self.mic.ui(ui) {
                    Some(Input::Pressed) => {
                        action = Some(Action::Interrupt);
                        self.mic.begin(ui.ctx());
                    }
                    Some(Input::Question(text, auto_send)) => {
                        self.question = text;
                        send = auto_send && !self.model.trim().is_empty();
                    }
                    None => (),
                }
                ui.add(
                    egui::TextEdit::multiline(&mut self.question)
                        .desired_rows(2)
                        .char_limit(800)
                        .hint_text("向正在直播的角色提问"),
                );
                if ui
                    .add_enabled(
                        !self.busy
                            && !self.question.trim().is_empty()
                            && !self.model.trim().is_empty(),
                        egui::Button::new("回答并播出"),
                    )
                    .clicked()
                    || send
                {
                    self.mic.cancel();
                    match crate::secrets::token() {
                        Ok(id) => {
                            action = Some(Action::Ask(
                                id,
                                self.model.trim().into(),
                                self.question.trim().into(),
                            ))
                        }
                        Err(e) => self.error = e.to_string(),
                    }
                }
            }
            for target in &snapshot.destinations {
                ui.horizontal(|ui| {
                    ui.strong(&target.destination);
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
                });
                if let Some(session) = &snapshot.session_id {
                    let connection = if target.state == "sending" {
                        target.connection
                    } else {
                        0
                    };
                    let current = target
                        .viewing
                        .iter()
                        .filter(|v| v.check.connection == connection);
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
                .add_enabled(!self.busy, egui::Button::new("停止本场转推"))
                .clicked()
            {
                action = Some(Action::Stop);
                self.mic.cancel();
            }
            ui.label("关闭工作台窗口后，转推在后台继续。重新打开此页可以接管本场。");
            if let Some(cmd) = action {
                self.submit(cmd);
            }
        } else {
            ui.label("填写平台提供的服务器地址和推流码。可只填写一个目标。");
            for (i, target) in self.inputs.iter_mut().enumerate() {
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
                    if target.server.trim_start().starts_with("rtmps://")
                        || target.trust_anchor.is_some()
                    {
                        ui.collapsing(format!("TLS 信任设置 · 目标 {}", i + 1), |ui| {
                            if let Some(anchor) = &target.trust_anchor {
                                ui.label(format!("专用 CA · {}", anchor.scope()));
                                if let Ok(hash) = anchor.fingerprint() {
                                    ui.monospace(hash);
                                }
                                if ui.button("恢复系统信任").clicked() {
                                    target.trust_anchor = None;
                                }
                            } else {
                                ui.label("使用系统受信任的证书机构");
                            }
                            if ui.button("为此主机和端口选择 CA 公共证书").clicked()
                                && let Some(path) = rfd::FileDialog::new()
                                    .add_filter("X.509 公共证书", &["pem", "cer", "crt", "der"])
                                    .pick_file()
                            {
                                match orange_program::output::server_url(
                                    target.server.trim(),
                                    "check",
                                )
                                .and_then(|u| {
                                    orange_credentials::rtmps::TrustAnchor::import(&u, &path)
                                }) {
                                    Ok(anchor) => {
                                        target.trust_anchor = Some(anchor);
                                        self.error.clear();
                                    }
                                    Err(e) => self.error = e.into(),
                                }
                            }
                        });
                    }
                    if self.use_actor {
                        ui.horizontal(|ui| {
                            for canvas in [Canvas::Landscape, Canvas::Portrait] {
                                ui.selectable_value(&mut target.canvas, canvas, canvas.label());
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label("服务器");
                        ui.add(
                            egui::TextEdit::singleline(&mut target.server)
                                .hint_text("rtmps://host/app"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("推流码");
                        ui.add(egui::TextEdit::singleline(&mut target.key).password(true));
                    });
                    ui.collapsing(
                        format!("从完整推流地址填写目标 {}", i + 1),
                        |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut target.combined)
                                    .password(true)
                                    .hint_text("rtmps://host/app/stream"),
                            );
                            if ui.button("拆分并替换地址和推流码").clicked() {
                                match split_publish_url(&target.combined) {
                                    Ok((server, key)) => {
                                        target.server = server;
                                        target.key = key;
                                        target.combined.clear();
                                        self.error.clear();
                                    }
                                    Err(e) => self.error = e.into(),
                                }
                            }
                        },
                    );
                });
            }
            let complete = self
                .inputs
                .iter()
                .all(|t| t.server.trim().is_empty() == t.key.trim().is_empty());
            let ready = complete && self.inputs.iter().any(|t| !t.server.trim().is_empty());
            if ui
                .add_enabled(
                    ready && !self.busy,
                    egui::Button::new(if self.use_actor {
                        "开始角色直播"
                    } else {
                        "启动接收与转推"
                    }),
                )
                .clicked()
            {
                if self.use_actor
                    && let Err(e) = room.rundown.validate(true)
                {
                    self.error = e;
                    return;
                }
                let targets = self
                    .inputs
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| !t.server.trim().is_empty())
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
                for target in &self.inputs {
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
                match serde_json::to_vec(&self.inputs)
                    .map_err(std::io::Error::other)
                    .and_then(|bytes| {
                        store
                            .save_destinations(room, &bytes)
                            .map_err(std::io::Error::other)
                    }) {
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
                            actor_key: if self.use_actor {
                                actor_key.clone()
                            } else {
                                "RTMP".into()
                            },
                        };
                        self.submit(Action::Start(
                            targets,
                            self.use_actor.then(|| {
                                let mut rundown = room.rundown.clone();
                                rundown.freeze(asset.content_digest().ok());
                                Box::new(NativeStart {
                                    rundown,
                                    name: actor_name.to_owned(),
                                    asset: asset.clone(),
                                    opening: room.opening.clone(),
                                })
                            }),
                            spec,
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
            .start(vec![("output-1".into(), target)], None, None)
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
            let restored = second.start(vec![], None, None)?.unwrap();
            assert_eq!(restored.destinations[0].state, "stopped");
            Ok(())
        })();
        second.execute(Action::Stop, None).unwrap();
        result.unwrap();
    }
}

use crate::room::RoomStore;
use eframe::egui;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const INPUT: &str = "127.0.0.1:19350";
const ADMIN: &str = "127.0.0.1:19351";

#[derive(Default, Clone, Deserialize, serde::Serialize)]
struct Target {
    server: String,
    key: String,
}

enum Action {
    Inspect,
    Start(Vec<(String, Target)>),
    Toggle(String, bool),
    Stop,
}

#[derive(Deserialize)]
struct Output {
    destination: String,
    enabled: bool,
    state: String,
    media_bytes: u64,
}

#[derive(Deserialize)]
struct Snapshot {
    source: String,
    destinations: Vec<Output>,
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
    BufReader::new(socket.take(65536)).read_line(&mut reply)?;
    let reply: Value =
        serde_json::from_str(&reply).map_err(|_| io::Error::other("无法验证媒体进程响应"))?;
    if reply.get("error").is_some() {
        return Err(io::Error::other("媒体进程拒绝操作"));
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
        request(self.address, &self.token, json!({"command":"snapshot"}))?
            .map(serde_json::from_value)
            .transpose()
            .map_err(io::Error::other)
    }

    fn start(&self, targets: Vec<(String, Target)>) -> io::Result<Option<Snapshot>> {
        if let Some(active) = self.inspect()? {
            return Ok(Some(active));
        }
        let dest: Vec<_> = targets
            .into_iter()
            .map(|(id, target)| json!({"id":id,"server":target.server,"stream_key":target.key}))
            .collect();
        let config = json!({"listen":self.input,"app":"live","stream_key":self.ingest_key,
            "control_listen":self.address,"control_token":self.token,"destinations":dest});
        let mut child = Command::new(&self.executable)
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let started = (|| {
            if let Some(mut pipe) = child.stdin.take() {
                writeln!(pipe, "{config}")?;
            }
            let end = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(active) = self.inspect()? {
                    return Ok(Some(active));
                }
                if child.try_wait()?.is_some() {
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

    fn execute(&self, action: Action) -> io::Result<Option<Snapshot>> {
        match action {
            Action::Inspect => self.inspect(),
            Action::Start(targets) => self.start(targets),
            Action::Toggle(id, enabled) => {
                request(
                    self.address,
                    &self.token,
                    json!({"command":"set_enabled","id":id,"enabled":enabled}),
                )?;
                self.inspect()
            }
            Action::Stop => {
                request(self.address, &self.token, json!({"command":"shutdown"}))?;
                Ok(None)
            }
        }
    }
}

pub struct Relay {
    inputs: [Target; 2],
    ingest_key: String,
    commands: mpsc::Sender<Action>,
    replies: mpsc::Receiver<io::Result<Option<Snapshot>>>,
    snapshot: Option<Snapshot>,
    busy: bool,
    last: Instant,
    error: String,
}

impl Relay {
    pub fn open(store: &mut RoomStore) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let [token, ingest_key] = store.relay_keys()?;
        let manager = Manager {
            executable: std::env::current_exe()?.with_file_name("orange-media-worker.exe"),
            input: INPUT.parse()?,
            address: ADMIN.parse()?,
            token,
            ingest_key: ingest_key.clone(),
        };
        let (commands, jobs) = mpsc::channel();
        let (result, replies) = mpsc::channel();
        std::thread::spawn(move || {
            for action in jobs {
                if result.send(manager.execute(action)).is_err() {
                    break;
                }
            }
        });
        let mut relay = Self {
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
        relay.submit(Action::Inspect);
        Ok(relay)
    }

    fn submit(&mut self, action: Action) {
        self.busy = self.commands.send(action).is_ok();
        if !self.busy {
            self.error = "后台控制线程已退出".into();
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, store: &RoomStore) {
        if let Ok(reply) = self.replies.try_recv() {
            self.busy = false;
            self.last = Instant::now();
            match reply {
                Ok(snapshot) => {
                    self.snapshot = snapshot;
                    self.error.clear();
                }
                Err(e) => self.error = e.to_string(),
            }
        }
        if !self.busy && self.last.elapsed() >= Duration::from_secs(2) {
            self.submit(Action::Inspect);
        }
        ui.ctx().request_repaint_after(if self.busy {
            Duration::from_millis(100)
        } else {
            Duration::from_secs(1)
        });
        ui.heading("外部节目转推");
        ui.add_space(8.0);
        ui.label("在 OBS 中选择自定义推流服务。启动接收后，即可把一路节目同时发送到选定目的地。");
        ui.horizontal(|ui| {
            ui.monospace(format!("rtmp://{INPUT}/live"));
            if ui.button("复制服务器地址").clicked() {
                ui.ctx().copy_text(format!("rtmp://{INPUT}/live"));
            }
            if ui.button("复制输入推流码").clicked() {
                ui.ctx().copy_text(self.ingest_key.clone());
            }
        });
        ui.separator();
        if let Some(snapshot) = &self.snapshot {
            ui.label(if snapshot.source == "publishing" {
                "正在接收节目"
            } else {
                "等待节目源"
            });
            let mut action = None;
            for target in &snapshot.destinations {
                ui.horizontal(|ui| {
                    ui.strong(&target.destination);
                    let label = match target.state.as_str() {
                        "sending" => "正在发送",
                        "retrying" => "断线重试",
                        "waiting_keyframe" => "等待关键帧",
                        "connecting" => "正在连接",
                        "waiting_source" => "等待输入",
                        "stopped" => "已停止",
                        _ => "状态未知",
                    };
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
            }
            ui.add_space(12.0);
            if ui
                .add_enabled(!self.busy, egui::Button::new("停止本场转推"))
                .clicked()
            {
                action = Some(Action::Stop);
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
                });
            }
            let complete = self
                .inputs
                .iter()
                .all(|t| t.server.trim().is_empty() == t.key.trim().is_empty());
            let ready = complete && self.inputs.iter().any(|t| !t.server.trim().is_empty());
            if ui
                .add_enabled(ready && !self.busy, egui::Button::new("启动接收与转推"))
                .clicked()
            {
                let targets = self
                    .inputs
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| !t.server.trim().is_empty())
                    .map(|(i, t)| {
                        (
                            format!("output-{}", i + 1),
                            Target {
                                server: t.server.trim().into(),
                                key: t.key.trim().into(),
                            },
                        )
                    })
                    .collect();
                match serde_json::to_vec(&self.inputs)
                    .map_err(std::io::Error::other)
                    .and_then(|bytes| {
                        store
                            .save_destinations(&bytes)
                            .map_err(std::io::Error::other)
                    }) {
                    Ok(()) => self.submit(Action::Start(targets)),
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
            server: "rtmp://127.0.0.1:9/live".into(),
            key: "test".into(),
        };
        let initial = first
            .start(vec![("output-1".into(), target)])
            .unwrap()
            .unwrap();
        drop(first);
        let second = create();
        let result = (|| -> io::Result<()> {
            assert_eq!(initial.source, "idle");
            assert!(request(address, "not-authorized", json!({"command":"shutdown"})).is_err());
            let state = second
                .execute(Action::Toggle("output-1".into(), false))?
                .unwrap();
            assert!(!state.destinations[0].enabled);
            let restored = second.start(vec![])?.unwrap();
            assert_eq!(restored.destinations[0].state, "stopped");
            Ok(())
        })();
        second.execute(Action::Stop).unwrap();
        result.unwrap();
    }
}

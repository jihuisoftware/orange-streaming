//! Read-only discovery and narrowly scoped emergency actions. Do not create a
//! Run here: dropping one would stop the programme. In particular neither
//! opening nor closing this panel claims a room, starts a feed or logs a resume.
use super::{
    Connection, Duration, Instant, Path, PathBuf, Result, Value, egui, json, mpsc, thread,
};
use crate::production::{cover_command, dashboard};
use orange_sessions::background::{self, Locator};

#[derive(Clone, PartialEq, Eq)]
struct Key {
    room: i64,
    session: String,
}
impl Key {
    fn label(&self) -> String {
        format!("房间 #{} · 场次 {}", self.room, &self.session[..8])
    }
}
#[derive(Clone, Copy)]
enum Action {
    Cover(u64),
    End,
}
struct Row {
    key: Key,
    checked: Instant,
    headline: String,
    timer: Option<orange_program::end_timer::Status>,
    automatic: Option<String>,
    warning: bool,
    source: &'static str,
    inputs: Vec<&'static str>,
    cover: Option<u64>,
}
impl Row {
    fn query(locator: Locator) -> Result<Self> {
        let key = Key {
            room: locator.room,
            session: locator.session.clone(),
        };
        let state = snapshot(&Connection::from_locator(locator))?;
        let (headline, warning) = dashboard::headline(&state);
        let gate = &state["standby"];
        let external = state["mode"] == "external";
        let source = if external {
            if state["source"] == "publishing" {
                "外部 RTMP 接流中"
            } else {
                "等待外部 RTMP"
            }
        } else if gate["pending"] == true {
            "备用切换中"
        } else if gate["active"] == true {
            "静音备用中"
        } else if state["source"] == "publishing" {
            "场景节目运行中"
        } else {
            "等待节目状态"
        };
        let mut inputs = vec![];
        if let Some(layers) = state["scene"]["capture_sources"].as_array() {
            for layer in layers {
                let label = match layer["kind"].as_str() {
                    Some("camera") => "摄像头",
                    Some("window") => "窗口",
                    Some("display") => "显示器",
                    _ => "视频采集",
                };
                if !inputs.contains(&label) {
                    inputs.push(label);
                }
            }
        }
        for (field, label) in [("microphone", "麦克风"), ("system", "系统声音")] {
            if state["mix"][field].is_object() {
                inputs.push(label);
            }
        }
        let cover = if external {
            None
        } else {
            cover_command(&state).and_then(|cmd| cmd["expected"].as_u64())
        };
        Ok(Self {
            key,
            checked: Instant::now(),
            timer: crate::production::end_timer::status(&state),
            automatic: crate::production::automation::summary(&state),
            headline,
            warning,
            source,
            inputs,
            cover,
        })
    }
}

fn snapshot(connection: &Connection) -> Result<Value> {
    connection.call(json!({"command":"snapshot","preview":false}))
}

fn checked_root(root: &Path) -> Result<(std::fs::File, Option<PathBuf>)> {
    let guard =
        orange_sessions::profile::access(root, false).map_err(|_| "请先等待资料操作结束")?;
    let dir = root.join("SceneStudio");
    let exists = |p: &Path| {
        crate::profile::exists(p, true).map_err(|_| "无法核对资料目录，请检查路径与权限")
    };
    let present = exists(root)? && exists(&dir)?;
    Ok((guard, present.then_some(dir)))
}

#[derive(Default)]
struct Report {
    rows: Vec<Row>,
    unavailable: usize,
}
fn scan(root: &Path) -> Result<Report> {
    let (_guard, dir) = checked_root(root)?;
    let Some(dir) = dir else {
        return Ok(Report::default());
    };
    let inventory = background::inventory(&dir).map_err(|_| "无法读取后台连接文件")?;
    let mut report = Report {
        unavailable: inventory.unavailable,
        ..Default::default()
    };
    // Keep a stalled local connection from holding up every healthy room.
    let mut entries = inventory.live.into_iter();
    loop {
        let batch: Vec<_> = entries
            .by_ref()
            .take(4)
            .map(|entry| {
                thread::Builder::new()
                    .name("background-check".into())
                    .spawn(move || Row::query(entry))
            })
            .collect();
        if batch.is_empty() {
            break;
        }
        for worker in batch {
            match worker.ok().and_then(|w| w.join().ok()).and_then(Result::ok) {
                Some(row) => report.rows.push(row),
                None => report.unavailable += 1,
            }
        }
    }
    Ok(report)
}

const CHANGED: &str = "场次已变化或无法确认身份，未操作。请刷新后核对";
fn act(root: &Path, key: &Key, action: Action) -> Result<&'static str> {
    let (_guard, dir) = checked_root(root)?;
    let dir = dir.ok_or(CHANGED)?;
    let locator = background::current(&dir, &key.session)
        .ok()
        .flatten()
        .filter(|l| l.room == key.room)
        .ok_or(CHANGED)?;
    let connection = Connection::from_locator(locator);
    let state = snapshot(&connection).map_err(|_| CHANGED)?;
    match action {
        Action::Cover(expected) => {
            let cmd = cover_command(&state)
                .filter(|cmd| state["mode"] != "external" && cmd["expected"] == expected)
                .ok_or(CHANGED)?;
            let reply = connection.call(cmd)?;
            let revision = reply["revision"]
                .as_u64()
                .ok_or("未确认备用切换，请检查节目")?;
            let until = Instant::now() + Duration::from_secs(5);
            while Instant::now() < until {
                let view = snapshot(&connection)?;
                let gate = &view["standby"];
                if gate["revision"] != revision {
                    break;
                }
                if gate["active"] == true && gate["pending"] == false {
                    return Ok("已切到静音备用。采集和输出仍会继续");
                }
                thread::sleep(Duration::from_millis(70));
            }
            Err("未确认遮挡，请立即检查节目")
        }
        Action::End => {
            let reply = connection.call(json!({"command":"shutdown"}))?;
            if reply["stopping"] != true {
                return Err("未收到下播确认，请检查节目");
            }
            let until = Instant::now() + Duration::from_secs(25);
            while Instant::now() < until {
                if matches!(background::held(&dir, &key.session), Ok(false)) {
                    if crate::profile::exists(&dir.join("studio.sqlite3"), false).unwrap_or(false)
                        && background::ended_cleanly(&dir, key.room, &key.session).unwrap_or(false)
                    {
                        return Ok("已结束本场，请核对录像和平台");
                    }
                    return Err("媒体进程已释放场次，未确认正常收尾。请检查录像和场次记录");
                }
                thread::sleep(Duration::from_millis(100));
            }
            Err("已请求下播，未确认结束。请核对场次和平台")
        }
    }
}

struct Job {
    key: Key,
    response: mpsc::Receiver<Result<&'static str>>,
}

fn spawn<T: Send + 'static>(
    ctx: &egui::Context,
    task: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<mpsc::Receiver<Result<T>>> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    thread::Builder::new()
        .name("studio-emergency".into())
        .spawn(move || {
            let _ = tx.send(task());
            ctx.request_repaint();
        })
        .map_err(|_| "无法启动后台检查线程")?;
    Ok(rx)
}

#[derive(Default)]
pub(crate) struct Panel {
    fetching: Option<mpsc::Receiver<Result<Report>>>,
    refresh: Option<Instant>,
    report: Option<Result<Report>>,
    confirm: Option<Key>,
    jobs: Vec<Job>,
    notices: Vec<(bool, String)>,
}
impl Panel {
    pub(crate) fn busy(&self) -> bool {
        !self.jobs.is_empty()
    }

    fn tick(&mut self, ctx: &egui::Context, root: &Path) {
        if let Some(rx) = &self.fetching {
            let report = match rx.try_recv() {
                Ok(v) => Some(v),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err("检查线程已退出，请刷新")),
            };
            if let Some(report) = report {
                if let Some(key) = &self.confirm
                    && !report
                        .as_ref()
                        .is_ok_and(|r| r.rows.iter().any(|row| &row.key == key))
                {
                    self.confirm = None;
                }
                self.report = Some(report);
                self.fetching = None;
                self.refresh = Some(Instant::now());
            }
        }
        self.jobs.retain(|job| {
            let result = match job.response.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(_) => Err("控制线程已退出，请核对输出"),
            };
            self.notices.insert(
                0,
                (
                    result.is_err(),
                    format!("{} · {}", job.key.label(), result.unwrap_or_else(|e| e)),
                ),
            );
            self.notices.truncate(5);
            self.refresh = None;
            false
        });
        if self.fetching.is_none()
            && self
                .refresh
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(2))
        {
            let path = root.to_owned();
            match spawn(ctx, move || scan(&path)) {
                Ok(rx) => self.fetching = Some(rx),
                Err(e) => {
                    self.report = Some(Err(e));
                    self.refresh = Some(Instant::now());
                }
            }
        }
        ctx.request_repaint_after(Duration::from_millis(300));
    }

    pub(crate) fn draw(&mut self, ui: &mut egui::Ui, root: &Path) {
        self.tick(ui.ctx(), root);
        ui.horizontal_wrapped(|ui| {
            ui.heading("独立房间后台管理");
            if ui.button("刷新场次").clicked() {
                self.refresh = None;
            }
            if self.fetching.is_some() {
                ui.spinner();
            }
        });
        ui.label(
            "仅列出本机当前用户已授权后台继续的独立场次，包括已接回的场次。关闭此页不会停止节目。",
        );
        ui.weak(
            "静音备用会保留采集和输出。恢复节目请回到原房间。外部 RTMP 的遮挡与静音由上游控制。",
        );
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.confirm = None;
        }
        for (warning, text) in &self.notices {
            if *warning {
                ui.colored_label(ui.visuals().warn_fg_color, text);
            } else {
                ui.strong(text);
            }
        }
        for job in &self.jobs {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(format!("{} · 等待媒体进程确认…", job.key.label()));
            });
        }
        let report = match &self.report {
            None => return,
            Some(Err(e)) => {
                ui.colored_label(ui.visuals().warn_fg_color, *e);
                return;
            }
            Some(Ok(report)) => report,
        };
        if report.unavailable > 0 {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "有 {} 个后台连接无法核对，仍可能在播出。请检查原工作台及平台。",
                    report.unavailable
                ),
            );
        } else if report.rows.is_empty() {
            ui.label("未检测到可连接的后台场次。");
        }
        let mut request = None;
        for row in &report.rows {
            let key = &row.key;
            ui.push_id(&key.session, |ui| {
                ui.group(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(key.label());
                        ui.label(row.source);
                    });
                    let stale = row.checked.elapsed() > Duration::from_secs(5);
                    if stale {
                        ui.colored_label(ui.visuals().warn_fg_color, "读数已过期，请刷新");
                    } else if row.warning {
                        ui.colored_label(ui.visuals().warn_fg_color, &row.headline);
                    } else if !row.headline.is_empty() {
                        ui.label(&row.headline);
                    }
                    if !stale && let Some(label) = &row.automatic {
                        ui.label(label);
                    }
                    if !stale && let Some(timer) = row.timer {
                        crate::production::end_timer::countdown(ui, timer, row.checked.elapsed());
                    }
                    if !row.inputs.is_empty() {
                        ui.label(format!("节目采集来源 · {}", row.inputs.join("、")));
                    }
                    if self.jobs.iter().any(|j| j.key == *key) {
                        return;
                    }
                    ui.horizontal_wrapped(|ui| {
                        if let Some(rev) = row.cover
                            && ui.button("紧急遮挡并静音").clicked()
                        {
                            request = Some((key.clone(), Action::Cover(rev)));
                        }
                        if self.confirm.as_ref() == Some(key) {
                            ui.strong("停止本场全部采集、录像和推流？");
                            if ui.button("确认结束本场").clicked() {
                                request = Some((key.clone(), Action::End));
                            }
                            if ui.button("取消下播").clicked() {
                                self.confirm = None;
                            }
                        } else if ui.button("结束本场…").clicked() {
                            self.confirm = Some(key.clone());
                        }
                    });
                })
            });
        }
        if let Some((key, action)) = request {
            self.confirm = None;
            let dir = root.to_owned();
            let target = key.clone();
            match spawn(ui.ctx(), move || act(&dir, &target, action)) {
                Ok(response) => self.jobs.push(Job { key, response }),
                Err(e) => self.notices = vec![(true, e.into())],
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    #[test]
    fn refusing_old_and_cross_room_requests_never_needs_a_draft_or_database() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Orange Streaming");
        let dir = root.join("SceneStudio");
        let leases = dir.join("session-leases");
        fs::create_dir_all(&leases).unwrap();
        let key = Key {
            room: 1,
            session: "a".repeat(32),
        };
        let lease = fs::File::create(leases.join(&key.session)).unwrap();
        lease.try_lock().unwrap();
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let locator = Locator {
            room: 1,
            session: key.session.clone(),
            token: "c".repeat(32),
            addr: socket.local_addr().unwrap(),
        };
        let _ticket = locator.register(&dir).unwrap();
        let wrong = Key {
            room: 2,
            session: key.session.clone(),
        };
        let previous = Key {
            room: 1,
            session: "b".repeat(32),
        };
        for stale in [&wrong, &previous] {
            assert_eq!(act(&root, stale, Action::End), Err(CHANGED));
        }
        assert_eq!(
            socket.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        let server = thread::spawn(move || {
            // All three actions must stop after the snapshot. No control
            // mutation may be sent, even for another show in this same room.
            for (session, mode) in [
                (&previous.session, "scene"),
                (&locator.session, "scene"),
                (&locator.session, "external"),
            ] {
                let until = Instant::now() + Duration::from_secs(5);
                let mut conn = loop {
                    if let Ok((socket, _)) = socket.accept() {
                        break socket;
                    }
                    assert!(Instant::now() < until);
                    thread::sleep(Duration::from_millis(10));
                };
                conn.set_nonblocking(false).unwrap();
                conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut line = String::new();
                BufReader::new(&conn).read_line(&mut line).unwrap();
                let cmd: Value = serde_json::from_str(&line).unwrap();
                assert_eq!(cmd["command"], "snapshot");
                assert_eq!(cmd["preview"], false);
                assert!(cmd["token"] == locator.token);
                let reply = json!({"session_id":session,"mode":mode,"standby":{"active":false,"pending":false,"revision":5}});
                writeln!(conn, "{reply}").unwrap();
            }
        });
        for action in [Action::End, Action::Cover(4), Action::Cover(5)] {
            assert_eq!(act(&root, &key, action), Err(CHANGED));
        }
        server.join().unwrap();
        assert!(!dir.join("studio.sqlite3").exists() && !dir.join("draft.json").exists());
    }

    #[test]
    fn discovery_respects_the_profile_transfer_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Orange Streaming");
        let lock = orange_sessions::profile::access(&root, true).unwrap();
        assert!(scan(&root).is_err());
        drop(lock);
        assert!(scan(&root).unwrap().rows.is_empty());
        assert!(!root.exists());
    }
}

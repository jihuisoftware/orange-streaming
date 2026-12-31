//! Use a separate connection while the normal controller is preloading a cut.
use super::*;
#[derive(Clone, Copy, Deserialize, serde::Serialize)]
pub(super) struct Status {
    trigger: Option<orange_program::scene::capture::Loss>,
    blocked_by: Option<orange_program::scene::capture::Loss>,
    revision: u64,
    active: bool,
    pending: bool,
    fallback: bool,
    #[serde(default)]
    custom_backup: bool,
    #[serde(default)]
    replace_supported: bool,
    #[serde(default)]
    loading_backup: bool,
    #[serde(default)]
    backup_missing: bool,
    sample_48k: Option<u64>,
    elapsed_ms: Option<u64>,
}
impl Status {
    pub(super) fn clock_gate(self) -> Option<u64> {
        (!self.active && !self.pending && !self.fallback).then_some(self.revision)
    }
}
pub(super) struct Panel {
    address: SocketAddr,
    token: String,
    pub slate: orange_program::standby::Slate,
    pub backup: crate::production::backup::Picker,
    replacement: crate::production::backup::Live,
    waiting: Option<mpsc::Receiver<io::Result<Status>>>,
    confirmed: Option<Status>,
    confirm: Option<(u64, Option<u64>)>,
    error: Option<String>,
}
fn send(
    address: SocketAddr,
    token: &str,
    session: &str,
    expected: u64,
    active: bool,
    scene: Option<u64>,
) -> io::Result<Status> {
    exchange(
        address,
        token,
        session,
        json!({"command":"set_standby","expected":expected,"active":active,"scene_version":scene}),
    )
}
fn exchange(
    address: SocketAddr,
    token: &str,
    session: &str,
    mut command: Value,
) -> io::Result<Status> {
    command["session_id"] = session.into();
    let call =
        |cmd| request(address, token, cmd)?.ok_or_else(|| io::Error::other("暂时无法连接媒体进程"));
    let reply = call(command)?;
    let revision = reply["revision"]
        .as_u64()
        .or_else(|| reply["accepted"].as_u64())
        .ok_or_else(|| io::Error::other("未收到备用画面请求确认"))?;
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let snap = call(json!({"command":"snapshot"}))?;
        if snap["session_id"] != session {
            return Err(io::Error::other("场次已更换"));
        }
        let state: Status =
            serde_json::from_value(snap["standby"].clone()).map_err(io::Error::other)?;
        if state.revision >= revision && !state.pending {
            return Ok(state);
        }
        if Instant::now() >= until {
            return Err(io::Error::other("尚未收到输出确认，请核对节目画面"));
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}
impl Panel {
    pub(super) fn endpoint(&self) -> (SocketAddr, String) {
        (self.address, self.token.clone())
    }
    pub fn new(address: SocketAddr, token: String) -> Self {
        Self {
            address,
            token,
            slate: Default::default(),
            backup: Default::default(),
            replacement: Default::default(),
            waiting: None,
            confirmed: None,
            confirm: None,
            error: None,
        }
    }
    pub fn reset(&mut self) {
        self.waiting = None;
        self.confirmed = None;
        self.confirm = None;
        self.error = None;
    }
    pub fn setup(&mut self, ui: &mut egui::Ui, store: &RoomStore, room: i64) {
        ui.collapsing("紧急备用画面 · F6",|ui|{
            ui.label("切换时覆盖所有画幅，并静音推流、录像与监听。采集及媒体播放继续，恢复前请核对场景和混音。");
            ui.horizontal_wrapped(|ui|{
                ui.label("提示语");
                let mut changed=ui.add(egui::TextEdit::singleline(&mut self.slate.message).char_limit(24)).changed();
                if ui.button("恢复默认").clicked(){self.slate=Default::default();changed=true;}
                if changed {
                    self.error=store.save_standby(room,&self.slate).err().map(|e|e.to_string());
                }
            });
            self.backup.show(ui,||store.scenes().ok().map(|d|d.scenes));
            if let Some(e)=&self.error{ui.colored_label(ui.visuals().error_fg_color,e);}
        });
    }
    pub fn show(&mut self, ui: &mut egui::Ui, s: &Snapshot, store: &RoomStore) -> bool {
        let (Some(session), Some(reported)) = (&s.session_id, s.standby) else {
            return false;
        };
        if s.source != "publishing" {
            return false;
        }
        if let Some(rx) = &self.waiting {
            match rx.try_recv() {
                Ok(result) => {
                    self.waiting = None;
                    match result {
                        Ok(state) => self.confirmed = Some(state),
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(_) => {
                    self.waiting = None;
                    self.error = Some("备用画面控制连接中断".into());
                }
            }
        }
        if self.confirmed.is_none_or(|v| {
            v.revision < reported.revision
                || (v.revision == reported.revision
                    && !reported.pending
                    && v.sample_48k <= reported.sample_48k)
        }) {
            self.confirmed = Some(reported);
        }
        let state = self.confirmed.unwrap();
        let waiting = self.waiting.is_some() || state.pending;
        let scene = s.scene["version"].as_u64();
        let key = (state.revision, scene);
        if self.confirm != Some(key)
            || state.blocked_by.is_some()
            || state.fallback
            || s.scene["pending"] == true
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.confirm = None;
        }
        let mut switch=!waiting && !state.active && !ui.ctx().wants_keyboard_input()
            && ui.input(|i|i.focused && i.events.iter().any(|e|matches!(e,
                egui::Event::Key{key:egui::Key::F6,pressed:true,repeat:false,modifiers,..} if modifiers.is_none())));
        ui.horizontal_wrapped(|ui| {
            if waiting {
                ui.spinner();
                ui.label("等待媒体进程确认画面和静音状态…");
            } else if state.active {
                ui.colored_label(ui.visuals().warn_fg_color, "备用画面 · 全部输出静音");
                if self.confirm == Some(key) {
                    let name = s.scene["name"].as_str().unwrap_or("本场节目");
                    ui.label(format!("恢复「{name}」并按当前混音输出声音？"));
                    switch = ui.button("确认恢复").clicked();
                    if ui.button("取消").clicked() {
                        self.confirm = None;
                    }
                } else if ui
                    .add_enabled(
                        state.blocked_by.is_none() && !state.fallback && s.scene["pending"] != true,
                        egui::Button::new("恢复节目…"),
                    )
                    .clicked()
                {
                    self.confirm = Some(key);
                }
            } else {
                switch |= ui
                    .button(
                        egui::RichText::new("紧急备用画面  F6")
                            .strong()
                            .color(ui.visuals().error_fg_color),
                    )
                    .clicked();
            }
            if (state.active || state.fallback) && state.custom_backup {
                if state.backup_missing {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "备用媒体不可用，已改用内置暂停画面",
                    );
                } else {
                    ui.strong("使用本场自定义静音备用场景");
                }
            }
            if state.fallback {
                ui.label("角色渲染中断，正在静音并显示备用画面。");
            }
            if !waiting && let (Some(at), Some(ms)) = (state.sample_48k, state.elapsed_ms) {
                ui.weak(format!(
                    "本机输出 {:.2} 秒 · 切换用时 {ms} ms",
                    at as f64 / 48000.
                ));
            }
        });
        if let Some(loss) = state.blocked_by {
            ui.colored_label(
                ui.visuals().error_fg_color,
                super::scenes::size_warning(&s.scene, loss).unwrap_or_else(|| {
                    format!(
                        "{} 暂无画面。请等待来源恢复、重新绑定并切场，或切到可用的场景。",
                        loss.description()
                    )
                }),
            );
        } else if let Some(loss) = state.trigger {
            ui.label(format!(
                "{} 曾中断。当前场景已无缺失的受保护来源，请核对画面后手动恢复。",
                loss.description()
            ));
        }
        let replacement = if state.active && state.replace_supported && !waiting && !switch {
            if state.loading_backup {
                ui.label("正在检查新的备用画面…");
                None
            } else {
                self.replacement.show(ui, session, state.revision, || {
                    store.scenes().ok().map(|d| d.scenes)
                })
            }
        } else {
            None
        };
        if switch || replacement.is_some() {
            let (tx, rx) = mpsc::channel();
            self.waiting = Some(rx);
            self.confirm = None;
            self.error = None;
            let (addr, token, session, ctx) = (
                self.address,
                self.token.clone(),
                session.clone(),
                ui.ctx().clone(),
            );
            std::thread::spawn(move || {
                let result = if let Some(cmd) = replacement {
                    exchange(addr, &token, &session, cmd)
                } else {
                    send(addr, &token, &session, state.revision, !state.active, scene)
                };
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        }
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        let blocked = switch
            || waiting
            || state.active
            || state.fallback
            || reported.revision != state.revision;
        if blocked {
            ui.weak("采集和媒体播放仍在后台继续。恢复前请核对画面、麦克风和混音。");
        }
        blocked
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum End {
    Broadcast,
    Recording(Option<u64>),
}
impl End {
    pub fn prompt(self, ui: &mut egui::Ui, s: &Snapshot, busy: bool) -> Option<bool> {
        let writing = matches!(
            s.recording["state"].as_str(),
            Some("recording" | "pausing" | "paused" | "waiting_keyframe" | "finishing")
        );
        if matches!(self,Self::Recording(run) if !writing || s.destinations.is_empty() || run!=s.recording["run"].as_u64())
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            return Some(false);
        }
        let (title, detail) = match self {
            Self::Recording(_) => ("确认停止录制", "保存最后一段录像，推流继续。"),
            Self::Broadcast if s.destinations.is_empty() => {
                ("确认结束本场", "停止本地节目并收尾录像。")
            }
            Self::Broadcast if writing => ("确认结束本场", "停止全部推流并收尾录像。"),
            Self::Broadcast => ("确认结束本场", "全部平台将停止接收本场节目。"),
        };
        let mut result = None;
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(detail);
                if ui.button("取消").clicked() {
                    result = Some(false);
                }
                if ui.add_enabled(!busy, egui::Button::new(title)).clicked() {
                    result = Some(true);
                }
            });
        });
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn end_actions_require_second_click_for_the_same_session() {
        let mut store =
            RoomStore::initialize(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        let mut room = store.load().unwrap();
        let manager = Manager {
            executable: Default::default(),
            input: "127.0.0.1:0".parse().unwrap(),
            address: "127.0.0.1:0".parse().unwrap(),
            token: "no-server".into(),
            ingest_key: "unused".into(),
        };
        let (commands, jobs) = mpsc::channel();
        let (result, replies) = mpsc::channel();
        let mut relay = Relay::connected(&manager, Default::default(), "", commands, replies);
        let mut settings = crate::listening::Settings::new(Default::default());
        let asset = orange_avatar::Asset::Builtin {
            id: "orange-duck".into(),
        };
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let state = |id: &str| {
            serde_json::from_value(json!({"source":"publishing","session_id":id,"mode":"external",
            "destinations":[{"destination":"one","state":"sending","enabled":true,"media_bytes":800}],
            "recording":{"state":"paused"}})).unwrap()
        };
        relay.snapshot = Some(state("old"));
        let mut draw = |events| {
            relay.last = Instant::now();
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1120., 1600.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        relay.show(ui, &mut store, &asset, "测试", &mut room, &mut settings)
                    });
                },
            )
        };
        let mut click = |label: &str, visible: bool| {
            draw(vec![]);
            let pos = draw(vec![]).shapes.iter().find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.job.text == label
                {
                    Some(t.visual_bounding_rect().center())
                } else {
                    None
                }
            });
            assert_eq!(pos.is_some(), visible, "{label}");
            if let Some(pos) = pos {
                let button = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                draw(vec![egui::Event::PointerMoved(pos), button(true)]);
                draw(vec![button(false)]);
            }
        };
        click("结束本场推流与录制", true);
        assert!(jobs.try_recv().is_err());
        click("取消", true);
        click("确认结束本场", false);
        click("结束本场推流与录制", true);
        result.send(Ok(Some(state("new")))).unwrap();
        click("确认结束本场", false);
        assert!(jobs.try_recv().is_err());
        click("单独停止录制", true);
        assert!(jobs.try_recv().is_err());
        click("确认停止录制", true);
        assert!(
            matches!(jobs.try_recv(),Ok((Action::StopRecording(None),Some((id,0)))) if id=="new")
        );
        result.send(Ok(Some(state("new")))).unwrap();
        click("结束本场推流与录制", true);
        click("确认结束本场", true);
        assert!(matches!(jobs.try_recv(),Ok((Action::Stop,Some((id,0)))) if id=="new"));
    }
    #[test]
    #[ignore = "requires release worker and a private temporary profile"]
    fn desktop_standby_reattaches_and_waits_for_final_recording() {
        if std::env::var_os("ORANGE_PRIVATE_END_TEST").is_none() {
            let profile = tempfile::tempdir().unwrap();
            let status = Command::new(std::env::current_exe().unwrap())
                .args([
                    "desktop_standby_reattaches_and_waits_for_final_recording",
                    "--ignored",
                    "--nocapture",
                ])
                .env("LOCALAPPDATA", profile.path())
                .env("ORANGE_PRIVATE_END_TEST", "1")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        let address = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let open = || Manager {
            executable: std::env::var_os("ORANGE_TEST_MEDIA_WORKER").unwrap().into(),
            input: "127.0.0.1:0".parse().unwrap(),
            address,
            token: "test-only-standby-1234567890123456789012".into(),
            ingest_key: "test-only".into(),
        };
        let session = "531b".repeat(8);
        let first = open();
        let directory = tempfile::tempdir().unwrap();
        let launch = Launch {
            id: session.clone(),
            room_id: 1,
            revision: 1,
            title: "结束验证".into(),
            actor_key: "test_pattern".into(),
        };
        let recording = Recording {
            clean: false,
            reserve_mib: orange_program::recording::MIN_RESERVE_MIB,
            keep_recent: None,
            container: Default::default(),
            directory: directory.path().into(),
            canvas: Some(Canvas::Landscape),
            segment_seconds: 60,
        };
        let (tx, _rx) = mpsc::channel();
        first
            .start(
                vec![],
                StartSource::Pattern(TestPattern::default()),
                Some(launch),
                Some(recording),
                Some(Mix::default()),
                Some(preflight::Task {
                    opening_inputs: Default::default(),
                    end_after_secs: Some(60),
                    video: Default::default(),
                    standby: Default::default(),
                    local_backup: Some(orange_program::scene::Scene::new(12, "备用卡".into())),
                    check_only: false,
                    result: tx,
                }),
            )
            .unwrap();
        let test = || -> io::Result<()> {
            let until = Instant::now() + Duration::from_secs(10);
            loop {
                let s = first.inspect()?.unwrap();
                if s.recording["state"] == "recording" {
                    break;
                }
                if Instant::now() > until {
                    return Err(io::Error::other("recording timed out"));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            assert!(send(address, &first.token, &session, 0, true, None)?.active);
            let second = open();
            let live = second.inspect()?.unwrap();
            assert!(live.standby.unwrap().active && live.standby.unwrap().custom_backup);
            let timer = live.end_timer.unwrap();
            assert_eq!(timer.revision, 1);
            assert!((1..=60000).contains(&timer.remaining_ms.unwrap()));
            let cancel = || {
                Action::EndTimer(orange_program::end_timer::Edit {
                    expected: 1,
                    change: orange_program::end_timer::Change::Cancel,
                })
            };
            assert!(second.execute(cancel(), Some(("0".repeat(32), 0))).is_err());
            let current = second
                .execute(cancel(), Some((session.clone(), 0)))?
                .unwrap()
                .end_timer
                .unwrap();
            assert_eq!(current.revision, 2);
            assert!(current.remaining_ms.is_none());
            assert!(
                second
                    .execute(cancel(), Some((session.clone(), 0)))
                    .is_err()
            );
            let changed = exchange(
                address,
                &second.token,
                &session,
                json!({"command":"replace_backup","expected":1,"backup":{"mode":"builtin"}}),
            )?;
            assert!(changed.active && !changed.custom_backup && changed.revision == 2);
            assert!(send(address, &second.token, &session, 1, false, None).is_err());
            assert!(!send(address, &second.token, &session, 2, false, None)?.active);
            Ok(())
        };
        let result = std::panic::catch_unwind(test);
        open()
            .execute(Action::Stop, Some((session.clone(), 0)))
            .unwrap();
        result.unwrap().unwrap();
        let profile = orange_sessions::user_data().unwrap();
        let record = orange_sessions::record(&profile, 1, &session).unwrap();
        assert_eq!(record.recordings.len(), 1);
        assert!(record.recordings[0].complete);
        assert_eq!(record.events.iter().filter(|e| e.2 == "standby").count(), 3);
        assert_eq!(
            record.events.iter().filter(|e| e.2 == "end_timer").count(),
            2
        );
        assert_eq!(
            orange_sessions::end_reason(&profile, &session)
                .unwrap()
                .as_deref(),
            Some("operator_stop")
        );
    }
}

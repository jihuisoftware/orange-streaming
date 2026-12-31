//! A live recording starts only after an operator confirms the exact settings
//! checked for this broadcast and recording run. Never reuse a deletion policy.
use super::{
    Canvas, Container, Recording, Value, default_recording, egui, json, mpsc, recording_limits,
    worker,
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const CHECK_TTL: Duration = Duration::from_secs(30);

#[derive(Clone, PartialEq, Eq)]
struct Request {
    session: String,
    run: u64,
    spec: Recording,
}
type Outcome = Result<Option<u64>, &'static str>;
struct Check {
    request: Request,
    result: Outcome,
    finished: Instant,
}
#[derive(Default)]
pub(super) struct Panel {
    pub(super) schedule: super::record_start::Panel,
    stop_pending: Option<(String, u64)>,
    draft: Option<Request>,
    checking: Option<mpsc::Receiver<Check>>,
    discard_pending: bool,
    checked: Option<Check>,
    error: Option<&'static str>,
}
impl Request {
    fn matches(&self, s: &Value, external: bool, available: [bool; 2]) -> bool {
        let rec = &s["recording"];
        self.spec.clean == (rec["clean"] == true)
            && (!self.spec.clean || rec["canvas"] == json!(self.spec.canvas))
            && s["session_id"] == self.session
            && (rec.is_null() && self.run == 0
                || rec["run"] == self.run
                    && (rec["can_restart"] == true || rec["can_redirect"] == true))
            && rec["busy_directory"]
                .as_str()
                .is_none_or(|p| Path::new(p) != self.spec.directory)
            && self.spec.validate(!external).is_ok()
            && match self.spec.canvas {
                None => external,
                Some(Canvas::Landscape) => available[0],
                Some(Canvas::Portrait) => available[1],
            }
    }
}
impl Panel {
    pub(super) fn select(
        &mut self,
        session: &str,
        run: u64,
        path: PathBuf,
        canvas: Option<Canvas>,
    ) {
        self.discard_pending = self.checking.is_some();
        self.schedule = Default::default();
        let mut spec = default_recording(path);
        spec.canvas = canvas;
        self.draft = Some(Request {
            session: session.to_owned(),
            run,
            spec,
        });
        self.checked = None;
        self.error = None;
    }
    fn check(&mut self, ctx: &egui::Context) {
        let Some(request) = self.draft.clone() else {
            return;
        };
        if self.checking.is_some() {
            return;
        }
        self.checked = None;
        self.error = None;
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        if std::thread::Builder::new()
            .name("live-directory-check".into())
            .spawn(move || {
                let result = orange_sessions::storage::check_directory(&request.spec);
                let _ = tx.send(Check {
                    request,
                    result,
                    finished: Instant::now(),
                });
                ctx.request_repaint();
            })
            .is_err()
        {
            self.error = Some("无法启动目录检查，请重试");
            return;
        }
        self.checking = Some(rx);
        self.discard_pending = false;
    }
    fn poll(&mut self) {
        let Some(rx) = &self.checking else { return };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Ok(report) if !self.discard_pending && self.draft.as_ref() == Some(&report.request) => {
                self.checked = Some(report)
            }
            Err(_) if !self.discard_pending => self.error = Some("目录检查已中断，请重试"),
            _ => {}
        }
        self.checking = None;
    }
    fn command(&self, s: &Value, external: bool, available: [bool; 2]) -> Option<Value> {
        let check = self.checked.as_ref()?;
        let draft = self.draft.as_ref()?;
        if &check.request != draft
            || check.finished.elapsed() >= CHECK_TTL
            || check.result.is_err()
            || !draft.matches(s, external, available)
        {
            return None;
        }
        Some(json!({"command":"start_recording","expected_run":draft.run,"recording":draft.spec}))
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        run: &worker::Run,
        s: &Value,
        external: bool,
        available: [bool; 2],
        fresh: bool,
    ) {
        self.poll();
        let Some(session) = s["session_id"].as_str() else {
            return;
        };
        let windows = serde_json::from_value(s["recording_windows"].clone()).ok();
        let schedule = super::record_start::status(s);
        let enabled = fresh && !run.stopping();
        if let Some(edit) =
            super::record_start::pending(ui, schedule, windows, &s["recording"], enabled)
        {
            run.send(json!({"command":"schedule_recording","edit":edit}));
        }
        if schedule.is_some_and(|v| v.remaining_ms.is_some()) {
            self.checked = None;
            self.draft = None;
            self.schedule = Default::default();
            return;
        }
        let rec = &s["recording"];
        if !matches!(
            rec["state"].as_str(),
            Some("recording" | "pausing" | "paused" | "waiting_keyframe")
        ) || self
            .stop_pending
            .as_ref()
            .is_some_and(|(id, n)| id != session || rec["run"] != *n)
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.stop_pending = None;
        }
        if !rec.is_null() && rec["can_restart"] != true && rec["can_redirect"] != true {
            self.draft = None;
            self.checked = None;
            self.error = None;
            let enabled = s["destinations"]
                .as_array()
                .is_some_and(|routes| routes.iter().any(|d| d["enabled"] == true));
            if let Some(number) = self.stop_pending.as_ref().map(|(_, n)| *n) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(if enabled {
                        "停止写入本地录像，已启用的线路继续推流。"
                    } else {
                        "停止录像后节目和采集仍在运行。要全部停止，请点「结束本场」。"
                    });
                    if ui.button("确认停止录像").clicked() {
                        run.send(json!({"command":"stop_recording","expected_run":number}));
                        self.stop_pending = None;
                    } else if ui.button("取消停录").clicked() {
                        self.stop_pending = None;
                    }
                });
            } else if let Some(number) = rec["run"].as_u64()
                && matches!(
                    rec["state"].as_str(),
                    Some("recording" | "pausing" | "paused" | "waiting_keyframe")
                )
                && ui
                    .button(if enabled {
                        "停止录像，继续推流"
                    } else {
                        "停止录像，保留本场"
                    })
                    .clicked()
            {
                self.stop_pending = Some((session.to_owned(), number));
            }
            return;
        }
        let number = if rec.is_null() {
            0
        } else if let Some(n) = rec["run"].as_u64() {
            n
        } else {
            return;
        };
        if self
            .draft
            .as_ref()
            .is_some_and(|d| d.session != session || d.run != number)
        {
            self.draft = None;
            self.checked = None;
            self.error = None;
        }
        if self.draft.is_none() {
            if ui.button("选择目录并设置录像…").clicked()
                && let Some(folder) = rfd::FileDialog::new().pick_folder()
            {
                let clean = rec["clean"] == true;
                let canvas = if clean {
                    serde_json::from_value(rec["canvas"].clone()).ok()
                } else if external {
                    None
                } else if available[0] {
                    Some(Canvas::Landscape)
                } else {
                    Some(Canvas::Portrait)
                };
                self.select(session, number, folder, canvas);
                if let Some(request) = &mut self.draft {
                    request.spec.clean = clean;
                }
            }
            return;
        }
        ui.group(|ui| {
            ui.strong("本次录像设置");
            let draft = self.draft.as_mut().unwrap();
            let original = draft.spec.clone();
            ui.horizontal_wrapped(|ui| {
                ui.label(draft.spec.directory.to_string_lossy());
                if ui.button("更换目录…").clicked()
                    && let Some(folder) = rfd::FileDialog::new().pick_folder()
                {
                    draft.spec.directory = folder;
                    draft.spec.keep_recent = None;
                    self.checked = None;
                }
            });
            ui.horizontal_wrapped(|ui| {
                if draft.spec.clean {
                    if let Some(canvas) = draft.spec.canvas {
                        ui.strong(format!("净版录像 · {}", canvas.label()));
                    }
                } else if external {
                    ui.label("上游原画幅");
                } else {
                    for (c, enabled) in [Canvas::Landscape, Canvas::Portrait]
                        .into_iter()
                        .zip(available)
                    {
                        if enabled {
                            ui.selectable_value(&mut draft.spec.canvas, Some(c), c.label());
                        }
                    }
                }
                ui.selectable_value(&mut draft.spec.container, Container::Mp4, "MP4");
                ui.selectable_value(&mut draft.spec.container, Container::Flv, "FLV");
                ui.add(
                    egui::DragValue::new(&mut draft.spec.segment_seconds)
                        .range(2..=86400)
                        .suffix(" 秒分段"),
                );
            });
            recording_limits(ui, &mut draft.spec);
            if original != draft.spec {
                self.discard_pending = self.checking.is_some();
                self.checked = None;
                self.error = None;
            }
            let valid = draft.matches(s, external, available);
            if !valid {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "请检查画幅和目录。正在收尾的录像目录暂时不可用。",
                );
            }
            let idle =
                rec.is_null() || (rec["can_restart"] == true && rec["draining_run"].is_null());
            let arm = self.schedule.settings(
                ui,
                session,
                number,
                (schedule, windows),
                Some(&draft.spec),
                enabled && valid && idle,
            );
            if self.schedule.enabled {
                self.checked = None;
                self.discard_pending = self.checking.is_some();
                if !idle {
                    ui.weak("请等上一段录像收尾完成再安排开录。");
                }
                if let Some(edit) = arm {
                    if run.try_command(json!({"command":"schedule_recording","edit":edit})) {
                        self.draft = None;
                        self.schedule = Default::default();
                    } else {
                        ui.weak("控制通道繁忙，请重试");
                    }
                } else if ui.button("取消本次录像设置").clicked() {
                    self.schedule = Default::default();
                    self.draft = None;
                }
                return;
            }
            if self
                .checked
                .as_ref()
                .is_some_and(|c| c.request != *draft || !valid || c.finished.elapsed() >= CHECK_TTL)
            {
                self.checked = None;
            }
            if let Some(c) = &self.checked {
                match c.result {
                    Err(e) => {
                        ui.colored_label(ui.visuals().warn_fg_color, e);
                    }
                    Ok(space) => {
                        let free = space
                            .map(|n| format!("可用 {} MiB", n / 1_048_576))
                            .unwrap_or_else(|| "无法取得剩余空间".into());
                        ui.label(format!(
                            "试写通过 · {free} · 预留 {} MiB · 从下一关键帧录制",
                            draft.spec.reserve_mib
                        ));
                    }
                }
            }
            if let Some(e) = self.error {
                ui.colored_label(ui.visuals().warn_fg_color, e);
            }
            let rolling = draft.spec.keep_recent.is_some();
            let cmd = self.command(s, external, available);
            ui.horizontal_wrapped(|ui| {
                if self.checking.is_some() {
                    ui.spinner();
                    ui.label("正在检查目录并试写…");
                    ui.ctx().request_repaint_after(Duration::from_millis(120));
                } else if let Some(cmd) = cmd {
                    let label = if rolling {
                        "确认录制并自动删除超额分段"
                    } else {
                        "确认开始录像"
                    };
                    if ui.button(label).clicked() {
                        if run.try_command(cmd) {
                            self.draft = None;
                            self.checked = None;
                            self.error = None;
                        } else {
                            self.error = Some("控制通道繁忙，请重试");
                        }
                    }
                } else if ui
                    .add_enabled(valid, egui::Button::new("检查录像目录"))
                    .clicked()
                {
                    self.check(ui.ctx());
                }
                if ui.button("取消本次录像设置").clicked() {
                    self.discard_pending = self.checking.is_some();
                    self.draft = None;
                    self.checked = None;
                    self.error = None;
                }
            });
        });
    }
}

#[cfg(test)]
impl Panel {
    pub(super) fn wait_for_check(&mut self) {
        let start = Instant::now();
        while self.checking.is_some() {
            self.poll();
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot() -> Value {
        json!({"session_id":"one","recording":{"run":3,"state":"failed","can_redirect":true,"busy_directory":"other"}})
    }

    #[test]
    fn clean_view_restarts_are_bound_to_the_checked_recording_canvas() {
        let tmp = tempfile::tempdir().unwrap();
        let mut panel = Panel::default();
        panel.select("one", 3, tmp.path().to_owned(), Some(Canvas::Portrait));
        panel.draft.as_mut().unwrap().spec.clean = true;
        let mut state = snapshot();
        state["recording"]["clean"] = true.into();
        state["recording"]["canvas"] = "portrait".into();
        panel.check(&Default::default());
        panel.wait_for_check();
        assert_eq!(
            panel.command(&state, false, [true, true]).unwrap()["recording"]["clean"],
            true
        );
        state["recording"]["canvas"] = "landscape".into();
        assert!(panel.command(&state, false, [true, true]).is_none());
        state["recording"]["clean"] = false.into();
        assert!(panel.command(&state, false, [true, true]).is_none());
    }
    #[test]
    fn restart_checks_settings_slot_and_session_before_confirmation() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_owned();
        let mut panel = Panel::default();
        panel.select("one", 3, root.clone(), Some(Canvas::Portrait));
        let spec = &mut panel.draft.as_mut().unwrap().spec;
        spec.container = Container::Flv;
        spec.segment_seconds = 44;
        spec.reserve_mib = 64;
        let mut state = snapshot();
        let both = [true, true];
        assert!(panel.command(&state, false, both).is_none());
        panel.check(&Default::default());
        panel.wait_for_check();
        let cmd = panel.command(&state, false, both).unwrap();
        assert_eq!(cmd["expected_run"], 3);
        assert_eq!(cmd["recording"]["canvas"], "portrait");
        // FLV is the wire default for legacy workers and omits this field.
        let received: Recording = serde_json::from_value(cmd["recording"].clone()).unwrap();
        assert_eq!(received.container, Container::Flv);
        assert_eq!(received, panel.draft.as_ref().unwrap().spec);
        assert_eq!(cmd["recording"]["segment_seconds"], 44);
        assert_eq!(cmd["recording"]["reserve_mib"], 64);
        assert!(fs_empty(&root));
        assert!(panel.command(&state, true, both).is_none());
        assert!(panel.command(&state, false, [true, false]).is_none());
        state["recording"]["busy_directory"] = json!(root);
        assert!(panel.command(&state, false, both).is_none());
        let mut other = snapshot();
        other["session_id"] = "two".into();
        assert!(panel.command(&other, false, both).is_none());
        other = snapshot();
        other["recording"]["run"] = 4.into();
        assert!(panel.command(&other, false, both).is_none());
        panel.draft.as_mut().unwrap().spec.reserve_mib = 128;
        assert!(panel.command(&snapshot(), false, both).is_none());
        panel.draft.as_mut().unwrap().spec.reserve_mib = 64;
        panel.checked.as_mut().unwrap().finished = Instant::now() - CHECK_TTL;
        assert!(panel.command(&snapshot(), false, both).is_none());
    }

    fn fs_empty(path: &Path) -> bool {
        std::fs::read_dir(path).unwrap().next().is_none()
    }

    #[test]
    fn external_restarts_never_reuse_a_stale_probe_or_retention_policy() {
        let tmp = tempfile::tempdir().unwrap();
        let mut p = Panel::default();
        let root = tmp.path().to_owned();
        let s = json!({"session_id":"one","recording":null});
        p.select("one", 0, root.clone(), None);
        p.check(&Default::default());
        p.select("one", 0, root.clone(), None);
        p.wait_for_check();
        assert!(p.checked.is_none());
        p.check(&Default::default());
        p.wait_for_check();
        let cmd = p.command(&s, true, [false, false]).unwrap();
        assert_eq!(cmd["expected_run"], 0);
        assert!(cmd["recording"]["canvas"].is_null());
        assert!(cmd["recording"]["keep_recent"].is_null());
        p.draft.as_mut().unwrap().spec.keep_recent = Some(1);
        assert!(p.command(&s, true, [false, false]).is_none());
        p.select("one", 0, root.join("missing"), None);
        assert!(p.draft.as_ref().unwrap().spec.keep_recent.is_none());
        p.check(&Default::default());
        p.wait_for_check();
        assert!(p.checked.as_ref().unwrap().result.is_err());
        assert!(p.command(&s, true, [false, false]).is_none());
        assert!(fs_empty(&root));
    }
}

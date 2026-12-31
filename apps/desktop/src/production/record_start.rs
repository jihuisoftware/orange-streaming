//! Review and probe a single delayed recording. Only the private command
//! carries the directory. A fresh controller reads the worker's countdown.
use eframe::egui;
use orange_program::{
    end_timer::{
        MAX_SECONDS, duration,
        start::{Edit, Status, Window, Windows},
    },
    recording::Recording,
};
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

mod window;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Timing {
    Delay(u32),
    Window(Window),
}
#[cfg(test)]
mod tests;

pub(crate) fn status(s: &Value) -> Option<Status> {
    serde_json::from_value(s.get("recording_start")?.clone()).ok()
}

pub(crate) fn countdown(ui: &mut egui::Ui, state: Status, age: Duration) {
    if let (Some(ms), Some(target)) = (state.remaining_ms, state.target) {
        let left = ms
            .saturating_sub(age.as_millis() as u64)
            .div_ceil(1000)
            .min(MAX_SECONDS.into()) as u32;
        let when = if left == 0 {
            "等待开录确认".into()
        } else {
            format!("距开录 {}", duration(left))
        };
        let canvas = target.canvas.map(|c| c.label()).unwrap_or("上游原画幅");
        let clean = if target.clean { " · 净版" } else { "" };
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("{when} · {canvas} · {:?}{clean}", target.container),
        );
        if let Some(n) = target.keep_recent {
            ui.weak(format!("将自动删除超额分段，保留最近 {n} 段。"));
        }
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
}

pub(crate) fn pending(
    ui: &mut egui::Ui,
    state: Option<Status>,
    windows: Option<Windows>,
    recording: &Value,
    enabled: bool,
) -> Option<Edit> {
    let state = state?;
    window::display(
        ui,
        windows.filter(|v| v.revision == state.revision),
        recording,
    );
    if state.declined {
        ui.colored_label(
            ui.visuals().error_fg_color,
            "定时开录未能启动，请检查录像状态和目录。",
        );
    }
    let ms = state.remaining_ms?;
    countdown(ui, state, Duration::ZERO);
    ui.add_enabled(enabled && ms > 0, egui::Button::new("取消定时开录"))
        .clicked()
        .then_some(Edit::Cancel {
            expected: state.revision,
        })
}

#[derive(Clone, PartialEq, Eq)]
struct Choice {
    session: String,
    run: u64,
    revision: u64,
    timing: Timing,
    recording: Recording,
}

impl Choice {
    fn probe(&self) -> Result<PathBuf, &'static str> {
        let path = &self.recording.directory;
        let approved = path.canonicalize().map_err(|_| "无法核对录像目录")?;
        orange_sessions::storage::check_directory(&self.recording)?;
        if path.canonicalize().ok().as_ref() != Some(&approved) || approved.to_str().is_none() {
            return Err("目录已变化，请重新选择并检查。");
        }
        Ok(approved)
    }
}

struct Checked {
    choice: Choice,
    result: Result<PathBuf, &'static str>,
    finished: Instant,
}

pub(crate) struct Panel {
    pub enabled: bool,
    seconds: u32,
    window: window::Panel,
    checking: Option<mpsc::Receiver<Checked>>,
    checked: Option<Checked>,
    error: Option<&'static str>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            enabled: false,
            seconds: 60,
            window: Default::default(),
            checking: None,
            checked: None,
            error: None,
        }
    }
}

impl Panel {
    fn probe(&mut self, ctx: egui::Context, choice: Choice) {
        self.checked = None;
        self.error = None;
        let (tx, rx) = mpsc::channel();
        if std::thread::Builder::new()
            .name("scheduled-recording-check".into())
            .spawn(move || {
                let result = choice.probe();
                let _ = tx.send(Checked {
                    choice,
                    result,
                    finished: Instant::now(),
                });
                ctx.request_repaint();
            })
            .is_ok()
        {
            self.checking = Some(rx);
        } else {
            self.error = Some("无法启动目录检查");
        }
    }

    fn poll(&mut self) {
        let Some(rx) = &self.checking else { return };
        match rx.try_recv() {
            Ok(check) => self.checked = Some(check),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => self.error = Some("目录检查已中断"),
        }
        self.checking = None;
    }

    fn confirmed(&self, choice: &Choice) -> Option<Edit> {
        let check = self.checked.as_ref()?;
        if &check.choice != choice || check.finished.elapsed() >= Duration::from_secs(30) {
            return None;
        }
        let expected = choice.revision;
        let after_run = choice.run;
        let recording = choice.recording.clone();
        let canonical = check.result.as_ref().ok()?.clone();
        Some(match choice.timing {
            Timing::Delay(seconds) => Edit::Arm {
                expected,
                after_run,
                seconds,
                recording,
                canonical,
            },
            Timing::Window(window) => Edit::Window {
                expected,
                after_run,
                window,
                recording,
                canonical,
            },
        })
    }

    pub(crate) fn settings(
        &mut self,
        ui: &mut egui::Ui,
        session: &str,
        run: u64,
        (status, windows): (Option<Status>, Option<Windows>),
        recording: Option<&Recording>,
        enabled: bool,
    ) -> Option<Edit> {
        let Some(state) = status.filter(|s| s.remaining_ms.is_none()) else {
            *self = Self::default();
            return None;
        };
        ui.checkbox(&mut self.enabled, "定时开录");
        if !self.enabled {
            self.poll();
            self.checked = None;
            return None;
        }
        let available = windows.is_some_and(|w| w.revision == state.revision);
        let timing = if self.window.select(ui, available) {
            self.window.show(ui, available).map(Timing::Window)
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label("确认后等待");
                ui.add(
                    egui::DragValue::new(&mut self.seconds)
                        .range(1..=MAX_SECONDS)
                        .suffix(" 秒"),
                );
                for (label, seconds) in [("10 秒", 10), ("5 分钟", 300), ("30 分钟", 1800)] {
                    if ui.button(label).clicked() {
                        self.seconds = seconds;
                    }
                }
            });
            ui.weak("倒计时由媒体进程执行，转入后台仍会开录。到时从下一关键帧开始，外部接流可能需等待。结束本场会撤销安排。");
            Some(Timing::Delay(self.seconds))
        };
        self.poll();
        let choice = recording.zip(timing).map(|(r, timing)| Choice {
            session: session.into(),
            run,
            revision: state.revision,
            timing,
            recording: r.clone(),
        });
        if self.checked.as_ref().is_some_and(|c| {
            Some(&c.choice) != choice.as_ref() || c.finished.elapsed() >= Duration::from_secs(30)
        }) {
            self.checked = None;
        }
        if self.checking.is_some() {
            ui.spinner();
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return None;
        }
        if let Some(message) = self
            .error
            .or_else(|| self.checked.as_ref()?.result.as_ref().err().copied())
        {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        let choice = choice?;
        if let Some(edit) = self.confirmed(&choice) {
            ui.strong(format!(
                "目录试写通过 · {} · 预留 {} MiB",
                match choice.timing {
                    Timing::Delay(seconds) => format!("{} 后开录", duration(seconds)),
                    Timing::Window(w) => window::label(w),
                },
                choice.recording.reserve_mib
            ));
            let label = if matches!(choice.timing, Timing::Window(_)) {
                if choice.recording.keep_recent.is_some() {
                    "确认录制时段并自动删除超额分段"
                } else {
                    "确认录制时段"
                }
            } else if choice.recording.keep_recent.is_some() {
                "确认定时开录并自动删除超额分段"
            } else {
                "确认定时开录"
            };
            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                self.checked = None;
                return Some(edit);
            }
        } else if ui
            .add_enabled(enabled, egui::Button::new("检查定时开录设置"))
            .clicked()
        {
            self.probe(ui.ctx().clone(), choice);
        }
        None
    }

    #[cfg(test)]
    pub(crate) fn period(&mut self, start: chrono::NaiveDateTime, end: chrono::NaiveDateTime) {
        self.window.set(start, end);
    }
    #[cfg(test)]
    pub(crate) fn delay(&mut self, seconds: u32) {
        self.seconds = seconds;
    }
    #[cfg(test)]
    pub(crate) fn wait(&mut self) {
        let start = Instant::now();
        while self.checking.is_some() {
            self.poll();
            assert!(start.elapsed() < Duration::from_secs(6));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(self.checked.as_ref().is_some_and(|c| c.result.is_ok()));
    }
}

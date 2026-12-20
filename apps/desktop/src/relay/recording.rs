use super::{Action, Canvas, Recording, Snapshot};
use eframe::egui;
use orange_program::recording::Container;
use std::path::PathBuf;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Mode {
    #[default]
    Stream,
    Record,
    Both,
}

pub(super) struct Panel {
    reserve_mib: u32,
    rolling: bool,
    keep: u16,
    container: Container,
    mode: Mode,
    folder: Option<PathBuf>,
    canvas: Canvas,
    seconds: u32,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            reserve_mib: orange_program::recording::MIN_RESERVE_MIB,
            rolling: false,
            keep: 5,
            container: Container::Flv,
            mode: Mode::Stream,
            folder: None,
            canvas: Canvas::Landscape,
            seconds: 1800,
        }
    }
}
impl Panel {
    pub fn started(&mut self) {
        self.rolling = false;
    }
    pub fn streaming(&self) -> bool {
        self.mode != Mode::Record
    }
    pub fn enabled(&self) -> bool {
        self.mode != Mode::Stream
    }
    fn selection(&self, generated: bool) -> Option<Recording> {
        let spec = Recording {
            reserve_mib: self.reserve_mib,
            keep_recent: self.rolling.then_some(self.keep),
            container: self.container,
            directory: self.folder.clone()?,
            canvas: generated.then_some(self.canvas),
            segment_seconds: self.seconds,
        };
        spec.validate(generated).ok()?;
        Some(spec)
    }
    pub fn spec(&self, generated: bool) -> Option<Recording> {
        if self.enabled() {
            self.selection(generated)
        } else {
            None
        }
    }
    pub fn configure(&mut self, ui: &mut egui::Ui, generated: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.strong("输出方式");
            ui.selectable_value(&mut self.mode, Mode::Stream, "仅推流");
            ui.selectable_value(&mut self.mode, Mode::Record, "仅录制");
            ui.selectable_value(&mut self.mode, Mode::Both, "推流并录制");
        });
        if self.mode == Mode::Record {
            ui.label("仅保存本机录像，不连接或更改已保存的推流目的地。");
        }
        if self.enabled() {
            self.options(ui, generated, None);
        }
    }
    fn options(&mut self, ui: &mut egui::Ui, generated: bool, live: Option<&Snapshot>) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("选择录像目录").clicked()
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                self.folder = Some(path);
            }
            if let Some(path) = &self.folder {
                ui.label(path.display().to_string());
            } else {
                ui.weak("请先选择保存目录");
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.container, Container::Flv, "FLV");
            ui.selectable_value(&mut self.container, Container::Mp4, "MP4（分片）");
            if generated {
                let available = |c| {
                    live.is_none_or(|s| {
                        s.recording_canvas == Some(c)
                            || s.destinations.iter().any(|d| d.canvas == Some(c))
                    })
                };
                for c in [Canvas::Landscape, Canvas::Portrait] {
                    if available(c) {
                        if !available(self.canvas) {
                            self.canvas = c;
                        }
                        ui.selectable_value(&mut self.canvas, c, c.label());
                    }
                }
            } else {
                ui.label("沿用输入画幅");
            }
            ui.add(
                egui::DragValue::new(&mut self.seconds)
                    .range(2..=86400)
                    .prefix("每段约 ")
                    .suffix(" 秒"),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("磁盘预留空间");
            ui.add(
                egui::DragValue::new(&mut self.reserve_mib)
                    .range(
                        orange_program::recording::MIN_RESERVE_MIB
                            ..=orange_program::recording::MAX_RESERVE_MIB,
                    )
                    .suffix(" MiB"),
            );
            for (n, label) in [(32, "32 MiB"), (1024, "1 GiB"), (5120, "5 GiB")] {
                ui.selectable_value(&mut self.reserve_mib, n, label);
            }
        });
        ui.weak("剩余空间低于预留值时停止录像，推流继续。预留值是停止阈值，不会提前占用磁盘。");
        ui.weak("从关键帧开始保存。暂停会结束当前分段，恢复时新建文件。");
        if self.container == Container::Mp4 {
            ui.weak("分片 MP4 使用 H.264 和 AAC-LC。中断后可在场次记录中另存可恢复的完整片段。");
        }
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.rolling, "本次录制只保留最近的完整分段");
            if self.rolling {
                ui.add(
                    egui::DragValue::new(&mut self.keep)
                        .range(1..=100)
                        .suffix(" 段"),
                );
            }
        });
        if self.rolling {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "超过 {} 段时自动永久删除本次录制最早的完整分段，不进入回收站。",
                    self.keep
                ),
            );
        }
    }
    pub fn controls(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        generated: bool,
        busy: bool,
    ) -> Option<Action> {
        let mut action = None;
        let r = &s.recording;
        let state = r["state"].as_str().unwrap_or("off");
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(match state {
                    "recording" => "● 正在录制",
                    "waiting_keyframe" => "录像等待音视频配置和关键帧",
                    "paused" => "录制已暂停",
                    "finishing" => "正在保存最后一段",
                    "failed" => "录制失败",
                    "stopped" => "录制已停止",
                    _ => "本地录像",
                });
                if r.is_object() {
                    ui.label(format!(
                        "{} · {} · {} 段 · {:.1} 秒 · {:.2} MiB",
                        if r["container"] == "mp4" {
                            "MP4"
                        } else {
                            "FLV"
                        },
                        match r["canvas"].as_str() {
                            Some("portrait") => "竖屏",
                            Some("landscape") => "横屏",
                            _ => "原画幅",
                        },
                        r["parts"].as_u64().unwrap_or(0),
                        r["duration_ms"].as_u64().unwrap_or(0) as f64 / 1000.,
                        r["bytes"].as_u64().unwrap_or(0) as f64 / 1048576.
                    ));
                }
                if matches!(state, "recording" | "paused" | "waiting_keyframe") {
                    let paused = state == "paused";
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(if paused {
                                "恢复录制"
                            } else {
                                "暂停录制"
                            }),
                        )
                        .clicked()
                    {
                        action = Some(Action::PauseRecording(!paused, r["run"].as_u64()));
                    }
                    if !s.destinations.is_empty()
                        && ui
                            .add_enabled(!busy, egui::Button::new("单独停止录制"))
                            .clicked()
                    {
                        action = Some(Action::StopRecording(r["run"].as_u64()));
                    }
                }
            });
            let reserve = r["reserve_mib"].as_u64().unwrap_or(32);
            if let Some(bytes) = r["free_bytes"].as_u64() {
                let mut free = format!(
                    "录像目录剩余 {:.2} GiB · 预留 {reserve} MiB",
                    bytes as f64 / 1073741824.
                );
                let seconds = r["remaining_seconds"].as_u64();
                if let Some(n) = seconds
                    && state == "recording"
                    && r["keep_recent"].is_null()
                {
                    free.push_str(&format!(
                        " · 按当前平均写入量估计可录 {} 小时 {} 分钟",
                        n / 3600,
                        n / 60 % 60
                    ));
                }
                if bytes.saturating_sub(reserve * 1024 * 1024) < 512 * 1024 * 1024
                    || seconds.is_some_and(|n| n < 300)
                {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("{free}，请留意剩余空间。"),
                    );
                } else {
                    ui.weak(free);
                }
            }
            if let Some(n) = r["keep_recent"].as_u64() {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("滚动保留最近 {n} 段 · 已清理 {} 段", r["expired"]),
                );
            }
            if r["retention_failed"] == true {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    "部分旧分段清理失败，已保留文件。请检查剩余空间。",
                );
            }
            if let Some(peak) = r["peak_queued_bytes"].as_u64() {
                let now = r["queued_bytes"].as_u64().unwrap_or(0);
                ui.weak(format!(
                    "录像待写 {:.1} KiB · 峰值 {:.1} KiB",
                    now as f64 / 1024.,
                    peak as f64 / 1024.
                ));
                let packets = r["queued_packets"].as_u64().unwrap_or(0);
                let capacity = r["packet_limit"].as_u64().unwrap_or(192);
                let age = r["write_busy_ms"].as_u64().unwrap_or(0);
                if let Some(count) = r["peak_queued_packets"].as_u64() {
                    ui.weak(format!(
                        "待写 {packets}/{capacity} 包 · 峰值 {count} 包 · 最慢写入 {} ms",
                        r["max_write_ms"]
                    ));
                }
                if now >= 12 * 1024 * 1024 || packets * 4 >= capacity * 3 || age >= 750 {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "录像写入积压，请检查磁盘速度与可用空间。",
                    );
                }
            }
            if let Some(run) = r["draining_run"].as_u64() {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("第 {run} 次录制仍在后台收尾，暂时无法使用该目录。"),
                );
            }
            if let Some(e) = r["error"].as_str() {
                ui.colored_label(ui.visuals().error_fg_color, e);
                if r["can_restart"] == false {
                    ui.weak(if r["can_redirect"] == true {
                        "原录像仍在收尾，可选择另一目录继续录制。"
                    } else {
                        "请等待旧录像收尾后重试。"
                    });
                } else {
                    ui.weak("可在下方重新选择目录并开始录制，新录像将从关键帧开始。");
                }
            }
            if let Some(path) = r["path"].as_str() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(path);
                    if ui.small_button("复制路径").clicked() {
                        ui.ctx().copy_text(path.into());
                    }
                });
            }
            if matches!(state, "off" | "failed" | "stopped") && s.session_id.is_some() {
                ui.collapsing("设置并开始本地录制", |ui| {
                    self.options(ui, generated, Some(s));
                    let spec = self.selection(generated);
                    let directory_free = spec.as_ref().is_some_and(|s| {
                        r["busy_directory"]
                            .as_str()
                            .is_none_or(|path| s.directory != std::path::Path::new(path))
                    });
                    let ready = r["can_restart"] != false || r["can_redirect"] == true;
                    if ui
                        .add_enabled(
                            !busy && ready && directory_free && s.source != "failed",
                            egui::Button::new("开始本地录制"),
                        )
                        .clicked()
                        && let Some(spec) = spec
                    {
                        action = Some(Action::StartRecording(spec, r["run"].as_u64()));
                        self.started();
                    }
                });
            }
        });
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        relay::{Manager, Relay, StartSource, Target},
        room::RoomStore,
    };
    use std::sync::mpsc;

    #[test]
    fn clicking_record_only_omits_even_preconfigured_targets() {
        let mut store =
            RoomStore::initialize(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        let mut room = store.load().unwrap();
        let revision = room.revision;
        let manager = Manager {
            executable: PathBuf::new(),
            input: "127.0.0.1:0".parse().unwrap(),
            address: "127.0.0.1:0".parse().unwrap(),
            token: "no-server".into(),
            ingest_key: "example".into(),
        };
        let (commands, jobs) = mpsc::channel();
        let (result, replies) = mpsc::channel();
        let targets = [
            Target {
                server: "rtmps://example.org/live".into(),
                key: "private".into(),
                ..Default::default()
            },
            Target {
                server: "unfinished address".into(),
                ..Default::default()
            },
        ];
        let mut relay = Relay::connected(&manager, targets, "", commands, replies);
        let dir = tempfile::tempdir().unwrap();
        relay.recording.folder = Some(dir.path().into());
        let mut settings = crate::listening::Settings::new(Default::default());
        let asset = orange_avatar::Asset::Builtin {
            id: "orange-duck".into(),
        };
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut draw = |events| {
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 1500.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        relay.show(ui, &mut store, &asset, "鸭子", &mut room, &mut settings);
                    });
                },
            )
        };
        for label in [
            "测试信号",
            "仅录制",
            "5 GiB",
            "MP4（分片）",
            "分辨率、帧率与编码器",
            "1920 × 1080",
            "30 fps",
            "开播前检查",
            "开始仅录制",
        ] {
            draw(vec![]);
            let pos = draw(vec![])
                .shapes
                .iter()
                .find_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape
                        && t.galley.job.text == label
                    {
                        Some(t.visual_bounding_rect().center())
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            let click = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            draw(vec![egui::Event::PointerMoved(pos), click(true)]);
            draw(vec![click(false)]);
            if label == "开播前检查" {
                let (
                    Action::Start(targets, StartSource::Pattern(_), _, Some(rec), Some(_), task),
                    None,
                ) = jobs.try_recv().unwrap()
                else {
                    panic!("missing check")
                };
                assert!(task.check_only && targets.is_empty());
                assert_eq!(rec.container, Container::Mp4);
                assert_eq!(rec.keep_recent, None);
                assert_eq!(rec.reserve_mib, 5120);
                assert_eq!(task.video.rate, orange_program::video::Rate::Fps30);
                assert_eq!(
                    task.video.resolution,
                    orange_program::video::Resolution::P1080
                );
                assert_eq!(rec.directory, dir.path());
                result.send(Ok(None)).unwrap();
            }
        }
        let (
            Action::Start(
                targets,
                StartSource::Pattern(_),
                launch,
                Some(recording),
                Some(mix),
                check,
            ),
            None,
        ) = jobs.try_recv().unwrap()
        else {
            panic!("record-only launch expected")
        };
        assert!(targets.is_empty());
        assert!(!check.check_only);
        assert_eq!(recording.container, Container::Mp4);
        assert_eq!(recording.reserve_mib, 5120);
        assert_eq!(check.video.rate, orange_program::video::Rate::Fps30);
        assert_eq!(check.video, store.video().unwrap());
        assert!(mix.microphone.is_none() && mix.system.is_none());
        assert_eq!(launch.revision, revision);
        assert_eq!(recording.directory, dir.path());
        assert_eq!(relay.inputs[0].key, "private");
        assert!(store.saved_destinations().unwrap().is_none());
    }
    #[test]
    fn record_only_disables_network_and_requires_a_directory() {
        let mut p = Panel::default();
        assert!(p.streaming() && !p.enabled());
        p.mode = Mode::Record;
        assert!(!p.streaming() && p.enabled() && p.spec(true).is_none());
        let dir = tempfile::tempdir().unwrap();
        p.folder = Some(dir.path().into());
        assert_eq!(p.spec(true).unwrap().container, Container::Flv);
        assert_eq!(p.spec(true).unwrap().keep_recent, None);
        p.rolling = true;
        assert_eq!(p.spec(true).unwrap().keep_recent, Some(5));
        p.started();
        assert_eq!(p.spec(true).unwrap().keep_recent, None);
        p.canvas = Canvas::Portrait;
        assert_eq!(p.spec(true).unwrap().canvas, Some(Canvas::Portrait));
        assert_eq!(p.spec(false).unwrap().canvas, None);
        p.mode = Mode::Both;
        assert!(p.streaming() && p.enabled());
        p.mode = Mode::Stream;
        assert!(p.spec(true).is_none());
    }
}

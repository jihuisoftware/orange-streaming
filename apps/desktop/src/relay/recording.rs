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
    marks: crate::history::marks::Live,
    schedule: crate::production::record_start::Panel,
    timer: crate::production::end_timer::Panel,
    record_move: crate::production::record_move::Panel,
    instant: crate::history::instant::Live,
    reserve_mib: u32,
    clean: bool,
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
            marks: Default::default(),
            schedule: Default::default(),
            timer: Default::default(),
            record_move: Default::default(),
            instant: Default::default(),
            reserve_mib: orange_program::recording::MIN_RESERVE_MIB,
            clean: false,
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
    pub fn clean_choice(&mut self, ui: &mut egui::Ui, scene: bool) {
        if scene && self.enabled() {
            crate::production::clean_choice(ui, &mut self.clean);
        } else {
            self.clean = false;
        }
    }
    pub fn started(&mut self) {
        self.schedule = Default::default();
        self.clean = false;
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
            clean: self.clean,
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
                let available = |c: Canvas| {
                    live.is_none_or(|s| {
                        if s.recording["clean"] == true {
                            return s.recording["canvas"] == c.key();
                        }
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
                    "除额外保留的文件外，超过 {} 段时自动永久删除本次录制最早的完整分段，不进入回收站。",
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
        let clean = r["clean"] == true;
        if clean {
            ui.strong("本场使用净版录像 · 即时回放沿用净版");
        }
        let state = r["state"].as_str().unwrap_or("off");
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(match state {
                    "recording" => "● 正在录制",
                    "waiting_keyframe" => "录像等待音视频配置和关键帧",
                    "pausing" => "正在暂停，保存末段",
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
            crate::production::dashboard::storage(ui, r, state);
            if let Some(edit) = self.timer.recording(
                ui,
                s.session_id.as_deref(),
                r,
                s.received.elapsed(),
                !busy && action.is_none(),
            ) {
                action = Some(Action::RecordingTimer(edit));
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
            if let Some(edit) = crate::production::record_keep::show(
                ui,
                s.session_id.as_deref(),
                r,
                !busy
                    && action.is_none()
                    && s.received.elapsed() < std::time::Duration::from_secs(3),
            ) {
                action = Some(Action::KeepRecordingPart(edit));
            }
            if let Some(edit) = crate::production::record_split::show(
                ui,
                s.session_id.as_deref(),
                r,
                !busy
                    && action.is_none()
                    && s.received.elapsed() < std::time::Duration::from_secs(3),
            ) {
                action = Some(Action::SplitRecording(edit));
            }
            if let Some(edit) = self.record_move.show(
                ui,
                s.session_id.as_deref(),
                r,
                !busy
                    && action.is_none()
                    && s.received.elapsed() < std::time::Duration::from_secs(3),
            ) {
                action = Some(Action::RelocateRecording(edit));
            }
            if let Some(mark) = self.marks.show(
                ui,
                s.session_id.as_deref(),
                r,
                !busy
                    && action.is_none()
                    && s.received.elapsed() < std::time::Duration::from_secs(3),
            ) {
                action = Some(Action::MarkRecording(mark));
            }
            if let Some(edit) = self.instant.show(
                ui,
                s.session_id.as_deref(),
                r,
                !busy
                    && action.is_none()
                    && s.received.elapsed() < std::time::Duration::from_secs(3),
            ) {
                action = Some(Action::InstantReplay(edit));
            }
            if let Some(path) = r["path"].as_str() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(path);
                    if ui.small_button("复制路径").clicked() {
                        ui.ctx().copy_text(path.into());
                    }
                });
            }
            let fresh = !busy && s.received.elapsed() < std::time::Duration::from_secs(3);
            if let Some(edit) = crate::production::record_start::pending(
                ui,
                s.recording_start,
                s.recording_windows,
                r,
                fresh,
            ) {
                action = Some(Action::ScheduleRecording(edit));
            }
            if s.recording_start.is_some_and(|t| t.remaining_ms.is_some()) {
                self.schedule = Default::default();
                return;
            }
            if matches!(state, "off" | "failed" | "stopped")
                && let Some(session) = s.session_id.as_deref()
            {
                ui.collapsing("设置并开始本地录制", |ui| {
                    self.options(ui, generated, Some(s));
                    let mut spec = self.selection(generated);
                    if clean && let Some(settings) = &mut spec {
                        settings.clean = true;
                        settings.canvas = serde_json::from_value(r["canvas"].clone()).ok();
                    }
                    let directory_free = spec.as_ref().is_some_and(|s| {
                        r["busy_directory"]
                            .as_str()
                            .is_none_or(|path| s.directory != std::path::Path::new(path))
                    });
                    let ready = r["can_restart"] != false || r["can_redirect"] == true;
                    let idle =
                        r.is_null() || (r["can_restart"] == true && r["draining_run"].is_null());
                    if let Some(edit) = self.schedule.settings(
                        ui,
                        session,
                        r["run"].as_u64().unwrap_or(0),
                        (s.recording_start, s.recording_windows),
                        spec.as_ref(),
                        fresh && idle && directory_free && s.source != "failed",
                    ) {
                        action = Some(Action::ScheduleRecording(edit));
                        self.started();
                        return;
                    }
                    if self.schedule.enabled {
                        if !idle {
                            ui.weak("请等上一段录像收尾完成再安排开录。");
                        }
                        return;
                    }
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
mod start_tests;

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
    #[ignore = "local Windows room, packaged worker, native playback and two FFmpeg receivers"]
    fn windows_room_reviews_a_saved_clip_while_recording_is_paused() {
        use crate::{
            production::tests::{finish, path},
            relay::{
                Scene,
                live_tests::{click, local_scene, manager},
            },
        };
        use std::time::{Duration, Instant};
        let dir = path("ORANGE_OUTPUT_TEST_HOME").join("room-replay");
        std::fs::create_dir(&dir).unwrap();
        let manager = manager();
        let mut scene = Scene::new(1, "Private replay".into());
        scene.add(orange_program::scene::Input::Pattern).unwrap();
        scene.tone = true;
        let (mut run, mut sinks, before) = local_scene(&manager, &dir, 1, 1, scene, true);
        let ctx = egui::Context::default();
        let mut panel = Panel::default();
        let press = |panel: &mut Panel, s: &Snapshot, label: &str| {
            click(label, |events| {
                let mut action = None;
                let out = ctx.run(
                    egui::RawInput {
                        focused: true,
                        events,
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1250., 1050.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            action = panel.controls(ui, s, true, false);
                        });
                    },
                );
                (out, action)
            })
        };
        run.send(press(&mut panel, &before, "开启缓存").unwrap())
            .unwrap();
        let ready =
            run.wait(|s| s.recording["replay"]["available_ms"].as_u64().unwrap_or(0) >= 2100);
        run.send(press(&mut panel, &ready, "保存回放  F4").unwrap())
            .unwrap();
        let saved = run.wait(|s| s.recording["replay"]["last"]["clip"]["number"] == 1);
        run.send(press(&mut panel, &saved, "再录 5 秒").unwrap())
            .unwrap();
        let collecting = run.wait(|s| s.recording["replay"]["collecting"]["after_ms"] == 5000);
        run.send(press(&mut panel, &collecting, "暂停录制").unwrap())
            .unwrap();
        let paused = run
            .wait(|s| s.recording["state"] == "paused" && s.recording["replay"]["saving"] == false);
        assert_eq!(paused.recording["replay"]["available_ms"], 0);
        assert_eq!(paused.recording["replay"]["count"], 1);
        assert!(paused.recording["replay"]["notice"].is_string());
        assert!(paused.recording["replay"]["collecting"].is_null());
        assert!(press(&mut panel, &paused, "静音查看回放").is_none());
        let deadline = Instant::now() + Duration::from_secs(10);
        let observed = loop {
            let s = panel.instant.observation().unwrap();
            if s["rgb"].is_array() && s["sample"].as_u64().unwrap_or_default() > 8000 {
                break s;
            }
            assert!(Instant::now() < deadline, "preview {s}");
            std::thread::sleep(Duration::from_millis(15));
        };
        let during = run.snapshot();
        assert_eq!(during.recording["state"], "paused");
        assert_eq!(
            during.recording["duration_ms"],
            paused.recording["duration_ms"]
        );
        assert_eq!(
            during.recording["replay"]["revision"],
            paused.recording["replay"]["revision"]
        );
        assert!(press(&mut panel, &during, "关闭回放预览").is_none());
        assert!(panel.instant.observation().is_none());
        run.send(press(&mut panel, &during, "恢复录制").unwrap())
            .unwrap();
        let resumed = run.wait(|s| {
            s.recording["state"] == "recording"
                && s.recording["segment_video_ms"].as_u64().unwrap_or(0) > 500
        });
        assert_eq!(resumed.recording["run"], before.recording["run"]);
        assert_eq!(resumed.destinations.len(), 2);
        for lane in &before.destinations {
            let current = resumed
                .destinations
                .iter()
                .find(|d| d.destination == lane.destination)
                .unwrap();
            assert_eq!(current.current(0), Some(lane.connection));
            assert!(current.media_bytes > lane.media_bytes);
        }
        run.send(Action::Stop).unwrap();
        for sink in &mut sinks {
            finish(sink);
        }
        let record =
            orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &run.1).unwrap();
        run.1.clear();
        assert_eq!(record.saved_clips.len(), 1);
        assert!(record.recordings.iter().all(|r| r.complete));
        assert_eq!(record.recordings.len(), 2);
        eprintln!(
            "Room replay evidence {}",
            serde_json::json!({"observed":observed,"paused_ms":paused.recording["duration_ms"],
            "postroll_cancelled_on_pause":true,"replay_frames":record.saved_clips[0].frames,"sealed_parts":record.recordings.len(),"connections_kept":true})
        );
    }

    /// Drive the room-specific action adapter as well as the shared widget.
    /// Both publishers and the local file must survive a stale second click.
    #[test]
    #[ignore = "packaged Windows worker and two local FFmpeg receivers"]
    fn windows_room_splits_only_the_recorder_and_rejects_a_stale_click() {
        exercise_split(false, false);
    }

    #[test]
    #[ignore = "packaged Windows worker, two local receivers and a disposable second directory"]
    fn windows_room_changes_directory_while_both_outputs_continue() {
        exercise_split(true, false);
    }

    #[test]
    #[ignore = "packaged Windows room, two local receivers and a second folder"]
    fn windows_room_plans_one_timed_recording_move() {
        exercise_split(true, true);
    }

    fn exercise_split(relocate: bool, timed: bool) {
        use crate::{
            production::tests::{finish, path},
            relay::{
                Scene,
                live_tests::{click, local_scene, manager},
            },
        };
        use std::{fs, path::Path, process::Command};
        let dir = path("ORANGE_OUTPUT_TEST_HOME").join(if timed {
            "room-timed-move"
        } else if relocate {
            "room-move"
        } else {
            "room-split"
        });
        fs::create_dir(&dir).unwrap();
        let manager = manager();
        let mut scene = Scene::new(1, "Local split check".into());
        scene.add(orange_program::scene::Input::Pattern).unwrap();
        scene.tone = true;
        scene.validate().unwrap();
        let (mut run, mut sinks, before) = local_scene(&manager, &dir, 1, 1, scene, true);
        assert!(before.recording["split"]["ready"] == true);
        let ctx = egui::Context::default();
        let mut panel = Panel::default();
        let target = dir.join("next-folder");
        let label = if relocate {
            fs::create_dir(&target).unwrap();
            panel.record_move.select(
                before.session_id.as_deref(),
                &before.recording,
                target.clone(),
            );
            if timed {
                "确认自动换目录"
            } else {
                "确认换目录续录"
            }
        } else {
            "新建录像分段"
        };
        let mut press = |label: &str| {
            click(label, |events| {
                let mut choice = None;
                let frame = ctx.run(
                    egui::RawInput {
                        focused: true,
                        events,
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1050., 820.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .show(ctx, |ui| choice = panel.controls(ui, &before, true, false));
                    },
                );
                (frame, choice)
            })
        };
        if timed {
            assert!(press("写盘故障时").is_none());
            assert!(press("按已录时长").is_none());
            assert!(press("5 秒后换目录").is_none());
        }
        let Some(request) = press(label) else {
            panic!("missing room split action")
        };
        let stale = match &request {
            Action::SplitRecording(v) if !relocate => Action::SplitRecording(*v),
            Action::RelocateRecording(v) if relocate => Action::RelocateRecording(v.clone()),
            _ => panic!("unexpected recording action"),
        };
        run.send(request).unwrap();
        if timed {
            let armed = run.wait(|s| s.recording["split"]["phase"] == "waiting");
            assert_eq!(
                armed.recording["relocation"]["plan"]["trigger"]["seconds"],
                5
            );
            assert_eq!(armed.recording["path"], before.recording["path"]);
        }
        let after = run.wait(|s| {
            assert_ne!(s.recording["state"], "failed");
            s.recording["split"]["phase"] == "complete"
                && s.recording["segment_video_ms"]
                    .as_u64()
                    .is_some_and(|t| t >= 850)
        });
        assert_eq!(after.recording["run"], before.recording["run"]);
        assert_eq!(after.recording["parts"], 2);
        assert_eq!(
            before.recording["monitor_epoch"],
            after.recording["monitor_epoch"]
        );
        assert!(run.send(stale).is_err());
        if relocate {
            assert_eq!(
                Path::new(after.recording["path"].as_str().unwrap()).parent(),
                Some(target.as_path())
            );
        }
        let final_view = run.snapshot();
        assert_eq!(final_view.destinations.len(), 2);
        for output in &before.destinations {
            let same = final_view
                .destinations
                .iter()
                .find(|lane| lane.destination == output.destination)
                .unwrap();
            assert_eq!(same.current(0), Some(output.connection));
            assert!(same.media_bytes > output.media_bytes);
        }
        run.send(Action::Stop).unwrap();
        for sink in &mut sinks {
            finish(sink);
        }
        let record =
            orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &run.1).unwrap();
        run.1.clear();
        assert_eq!(record.recording_runs.len(), 1);
        assert_eq!(record.recordings.len(), 2);
        let decode = |file: &Path| {
            let output = Command::new(path("FFMPEG_BIN").join("ffmpeg.exe"))
                .args(["-nostdin", "-v", "error", "-xerror", "-i"])
                .arg(file)
                .args([
                    "-an",
                    "-vf",
                    "scale=16:16",
                    "-fps_mode",
                    "passthrough",
                    "-pix_fmt",
                    "gray",
                    "-f",
                    "rawvideo",
                    "-",
                ])
                .output()
                .unwrap();
            assert!(output.status.success());
            assert_eq!(output.stdout.len() % 256, 0);
            output.stdout.len() / 256
        };
        let parts = record
            .recordings
            .iter()
            .map(|r| {
                assert!(r.complete && !r.expired);
                decode(Path::new(&r.path))
            })
            .collect::<Vec<_>>();
        let streams = ["one.flv", "two.flv"].map(|name| decode(&dir.join(name)));
        assert!(parts.iter().all(|&n| n >= 20));
        assert!(streams.iter().all(|&n| n >= 40));
        eprintln!(
            "{} {}",
            if relocate {
                if timed {
                    "Timed room evidence"
                } else {
                    "Room move evidence"
                }
            } else {
                "Room split evidence"
            },
            serde_json::json!({"version":env!("CARGO_PKG_VERSION"),
            "parts":parts,"streams":streams,"connections_kept":true,"stale_refused":true,"single_run":true,"pointer":true})
        );
    }

    #[test]
    #[ignore = "Windows room with a local programme, live recording and two loopback receivers"]
    fn windows_room_stops_only_the_current_recording_on_deadline() {
        use crate::{
            production::tests::{finish, path},
            relay::{
                Scene,
                live_tests::{click, local_scene, manager},
            },
        };
        let dir = path("ORANGE_OUTPUT_TEST_HOME").join("timer-room");
        std::fs::create_dir(&dir).unwrap();
        let manager = manager();
        let mut scene = Scene::new(1, "Timed recording".into());
        scene.add(orange_program::scene::Input::Pattern).unwrap();
        scene.tone = true;
        let (mut run, mut sinks, before) = local_scene(&manager, &dir, 1, 1, scene, true);
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut panel = Panel::default();
        panel.timer.arm(3);
        let mut press = |label: &str| {
            click(label, |events| {
                let mut choice = None;
                let frame = ctx.run(
                    egui::RawInput {
                        focused: true,
                        events,
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1080., 880.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .show(ctx, |ui| choice = panel.controls(ui, &before, true, false));
                    },
                );
                (frame, choice)
            })
        };
        assert!(press("定时停录").is_none());
        assert!(press("设置停录倒计时").is_none());
        let Some(Action::RecordingTimer(edit)) = press("确认定时停录") else {
            panic!("missing recording deadline")
        };
        run.send(Action::RecordingTimer(edit)).unwrap();
        let armed = run.wait(|s| s.recording["stop_timer"]["revision"] == 1);
        assert!(run.send(Action::RecordingTimer(edit)).is_err());
        run.send(Action::PauseRecording(true, Some(edit.run)))
            .unwrap();
        let paused = run.wait(|s| s.recording["state"] == "paused");
        let ended = run.wait(|s| s.recording["state"] == "stopped");
        assert_eq!(ended.recording["timer_elapsed"], true);
        assert_eq!(
            ended.recording["duration_ms"],
            paused.recording["duration_ms"]
        );
        assert_eq!(ended.destinations.len(), 2);
        for lane in &armed.destinations {
            let after = ended
                .destinations
                .iter()
                .find(|v| v.destination == lane.destination)
                .unwrap();
            assert_eq!(after.current(0), Some(lane.connection));
            assert!(after.media_bytes > lane.media_bytes);
        }
        let spec:Recording=serde_json::from_value(serde_json::json!({"directory":dir,"canvas":"landscape","container":"mp4","segment_seconds":60})).unwrap();
        run.send(Action::StartRecording(spec, Some(edit.run)))
            .unwrap();
        let restarted = run.wait(|s| {
            s.recording["run"] == edit.run + 1
                && s.recording["duration_ms"].as_u64().unwrap_or(0) > 900
        });
        assert_eq!(restarted.recording["stop_timer"]["revision"], 0);
        assert!(restarted.recording["stop_timer"]["remaining_ms"].is_null());
        assert!(run.send(Action::RecordingTimer(edit)).is_err());
        run.send(Action::Stop).unwrap();
        for sink in &mut sinks {
            finish(sink);
        }
        let history =
            orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &run.1).unwrap();
        run.1.clear();
        assert_eq!(history.recording_runs.len(), 2);
        assert_eq!(history.recordings.len(), 2);
        assert!(
            history
                .recordings
                .iter()
                .all(|item| item.complete && item.bytes > 0)
        );
        eprintln!(
            "Room recording timer {}",
            serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"stopped_while_paused":true,"connections_kept":true,"duplicate_rejected":true,"stale_run_rejected":true,"sealed_ms":history.recordings.iter().map(|f|f.duration_ms).collect::<Vec<_>>()})
        );
    }

    #[test]
    #[ignore = "Windows rolling retention and two local RTMP receivers"]
    fn windows_room_keeps_a_closed_part_during_the_next_recording() {
        use crate::{
            production::tests::{finish, path},
            relay::{
                Scene,
                live_tests::{click, local_scene, manager},
            },
        };
        let dir = path("ORANGE_OUTPUT_TEST_HOME").join("keep-closed");
        std::fs::create_dir(&dir).unwrap();
        let manager = manager();
        let mut scene = Scene::new(1, "Keep closed".into());
        scene.add(orange_program::scene::Input::Pattern).unwrap();
        scene.tone = true;
        let (mut run, mut sinks, before) = local_scene(&manager, &dir, 1, 1, scene, true);
        run.send(Action::StopRecording(Some(1))).unwrap();
        run.wait(|s| s.recording["can_restart"] == true);
        let spec:Recording=serde_json::from_value(serde_json::json!({"directory":dir,"canvas":"landscape","container":"mp4","segment_seconds":2,"keep_recent":1})).unwrap();
        run.send(Action::StartRecording(spec, Some(1))).unwrap();
        let s = run.wait(|s| {
            s.recording["parts"] == 2
                && s.recording["segment_video_ms"]
                    .as_u64()
                    .is_some_and(|ms| ms >= 320)
        });
        let ctx = egui::Context::default();
        let mut panel = Panel::default();
        let Some(Action::KeepRecordingPart(edit)) = click("保留第 1 段", |events| {
            let mut out = None;
            let frame = ctx.run(
                egui::RawInput {
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        out = panel.controls(ui, &s, true, false);
                    });
                },
            );
            (frame, out)
        }) else {
            panic!("missing closed part action")
        };
        assert_eq!((edit.run, edit.part, edit.limit), (2, 1, 1));
        run.send(Action::KeepRecordingPart(edit)).unwrap();
        assert!(run.send(Action::KeepRecordingPart(edit)).is_err());
        let after = run.wait(|s| {
            s.recording["parts"] == 3
                && s.recording["segment_video_ms"]
                    .as_u64()
                    .is_some_and(|ms| ms >= 400)
        });
        assert_eq!(after.recording["protection"]["count"], 1);
        assert_eq!(after.recording["protection"]["pending"], 0);
        assert_eq!(after.recording["protection"]["unconfirmed"], 0);
        assert_eq!(after.recording["expired"], 0);
        for target in &before.destinations {
            assert!(
                after
                    .destinations
                    .iter()
                    .any(|v| v.destination == target.destination
                        && v.current(0) == Some(target.connection))
            );
        }
        run.send(Action::Stop).unwrap();
        for sink in &mut sinks {
            finish(sink);
        }
        let h = orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &run.1).unwrap();
        run.1.clear();
        assert_eq!(h.recordings.len(), 4);
        for (i, file) in h.recordings.iter().enumerate() {
            assert_eq!(file.kept, i == 1);
            assert_eq!(file.expired, i == 2);
            assert_ne!(std::path::Path::new(&file.path).exists(), file.expired);
        }
        eprintln!(
            "Room retention evidence {}",
            serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"run":2,"kept_part":1,
            "expired_part":2,"previous_run_unchanged":true,"pointer":true,"both_connections_kept":true,"duplicate_denied":true})
        );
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

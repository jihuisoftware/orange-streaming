//! Time edits stay in this panel until the operator applies a valid pair.
//! Preview and live output keep independent immutable scene snapshots.
use crate::timecode::{position, timestamp};
use eframe::egui;
use orange_program::scene::media::{Clip, MediaFile, Playback, Trim};

#[derive(Default)]
pub(super) struct Editor(Option<Draft>);

struct Draft {
    owner: (u32, u32),
    file: MediaFile,
    saved: Trim,
    start: String,
    end: String,
    trial: Option<Trim>,
}
impl Draft {
    fn new(owner: (u32, u32), clip: &Clip) -> Self {
        Self {
            owner,
            file: clip.file.clone(),
            saved: clip.trim,
            trial: None,
            start: timestamp(u64::from(clip.trim.start_ms)),
            end: clip
                .trim
                .end_ms
                .map(|ms| timestamp(u64::from(ms)))
                .unwrap_or_default(),
        }
    }
    fn resolve(&self, file_duration: u64) -> Result<(Trim, u64), &'static str> {
        let parse = |text: &str| {
            position(text)
                .ok()
                .and_then(|n| n.and_then(|ms| u32::try_from(ms).ok()))
                .ok_or("请输入时:分:秒.毫秒，例如 00:01:23.500")
        };
        let trim = Trim {
            start_ms: parse(&self.start)?,
            end_ms: if self.end.trim().is_empty() {
                None
            } else {
                Some(parse(&self.end)?)
            },
        };
        if file_duration == 0 {
            return Err("等待解码器读取原片时长。若区间无效，可恢复完整素材。");
        }
        trim.duration(file_duration)
            .map(|duration| (trim, duration))
    }
}

pub(super) fn label(trim: Trim) -> String {
    format!(
        "{} — {}",
        timestamp(u64::from(trim.start_ms)),
        trim.end_ms
            .map(|v| timestamp(u64::from(v)))
            .unwrap_or_else(|| "原片结尾".into())
    )
}

impl Editor {
    pub(super) fn active(&self) -> Option<(u32, Trim)> {
        let draft = self.0.as_ref()?;
        Some((draft.owner.1, draft.trial?))
    }
    /// The rehearsal belongs to one saved source. Never transfer it to a
    /// replacement, a locked layer or another scene with the same layer ID.
    pub(super) fn trial_clip(
        &mut self,
        scene: &orange_program::scene::Scene,
    ) -> Option<(u32, Clip)> {
        let (id, range) = self.active()?;
        let draft = self.0.as_ref()?;
        let found = scene.layers.iter().find(|l| l.id == id && !l.locked);
        if let Some(orange_program::scene::Input::Media { clip }) = found.map(|layer| &layer.input)
            && draft.owner.0 == scene.id
            && draft.file == clip.file
            && draft.saved == clip.trim
        {
            let mut preview = clip.clone();
            preview.trim = range;
            preview.repeat = true;
            return Some((id, preview));
        }
        self.0 = None;
        None
    }
    pub(super) fn stop_trial(&mut self) {
        if let Some(draft) = &mut self.0 {
            draft.trial = None;
        }
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        owner: (u32, u32),
        clip: &mut Clip,
        reading: Option<Playback>,
    ) {
        if self
            .0
            .as_ref()
            .is_some_and(|d| d.owner != owner || d.file != clip.file || d.saved != clip.trim)
        {
            self.0 = None;
        }
        if let Some((_, trial)) = self.active() {
            let loaded = reading.as_ref().is_some_and(|p| {
                p.trim == trial && p.error.is_none() && !p.buffering && p.duration > 0
            });
            ui.group(|ui| {
                ui.strong(format!("循环试播 · {}", label(trial)));
                ui.weak("仅供预览。停止试播后可以继续调整入点和出点。");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("停止试播").clicked() {
                        self.stop_trial();
                    } else if ui
                        .add_enabled(
                            loaded && trial != clip.trim,
                            egui::Button::new("应用播放区间"),
                        )
                        .clicked()
                    {
                        clip.trim = trial;
                        self.0 = None;
                    } else if ui.button("取消选段").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        self.0 = None;
                    }
                });
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if self.0.is_none() && ui.button("编辑播放区间…").clicked() {
                self.0 = Some(Draft::new(owner, clip));
            }
            if !clip.trim.full() {
                ui.label(label(clip.trim));
                if ui.small_button("恢复完整素材").clicked() {
                    clip.trim = Trim::default();
                    self.0 = None;
                }
            }
        });
        let Some(draft) = &mut self.0 else { return };
        let len = reading.as_ref().map_or(0, |s| s.file_duration);
        let paused = reading
            .as_ref()
            .filter(|s| {
                s.paused && !s.finished && !s.buffering && s.error.is_none() && s.duration > 0
            })
            .map(|s| s.source_position() / 48);
        let mut close = false;
        ui.group(|ui| {
            if let Some(p) = &reading && len > 0 {
                ui.label(format!(
                    "原片位置 {} / {}",
                    timestamp(p.source_position() / 48),
                    timestamp(len / 48)
                ));
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("入点");
                ui.add(egui::TextEdit::singleline(&mut draft.start).desired_width(125.).char_limit(16));
                if ui.add_enabled(paused.is_some(), egui::Button::new("用暂停位置设入点")).clicked()
                    && let Some(ms) = paused {
                    draft.start = timestamp(ms);
                }
                if ui.small_button("从头").clicked() {
                    draft.start = timestamp(0);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("出点");
                ui.add(egui::TextEdit::singleline(&mut draft.end).desired_width(125.).char_limit(16).hint_text("原片结尾"));
                if ui.add_enabled(paused.is_some(), egui::Button::new("用暂停位置设出点")).clicked()
                    && let Some(ms) = paused {
                    draft.end = timestamp(ms);
                }
                if ui.small_button("到片尾").clicked() {
                    draft.end.clear();
                }
            });
            let range = draft.resolve(len);
            match range {
                Ok((_, n)) => {
                    ui.label(format!("所选时长 {} · 不含出点", timestamp(n / 48)));
                }
                Err(e) => {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(range.is_ok() && reading.as_ref().is_some_and(|p|p.error.is_none()),
                    egui::Button::new("循环试播选段")).on_hover_text("仅在草稿中循环播放选段。停止试听设备输出，不保存或切场。").clicked()
                    && let Ok((trim,_))=range {
                    draft.trial=Some(trim);
                    ui.ctx().request_repaint();
                }
                if ui.add_enabled(range.is_ok_and(|(r, _)| r != clip.trim), egui::Button::new("应用播放区间")).clicked()
                    && let Ok((trim, _)) = range {
                    clip.trim = trim;
                    close = true;
                }
                if ui.button("取消选段").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
            });
            ui.weak("输入原片时间或暂停预览后定位。应用后从入点重新预览，循环和自动切场按选段执行。移交时仍包含完整原文件。");
        });
        if close {
            self.0 = None
        }
    }
}

#[test]
fn out_of_bounds_and_unfinished_input_leave_the_draft_untouched() {
    use orange_program::scene::media::Format;
    let clip = Clip::new(MediaFile {
        format: Format::Mp4,
        digest: "a".repeat(64),
    });
    let mut draft = Draft::new((1, 1), &clip);
    for invalid in ["", "00:02", "00:00:00.1000", "00:00:09.970", "00:00:10"] {
        draft.start = invalid.into();
        assert!(draft.resolve(480000).is_err());
    }
    draft.start = "00:00:02.25".into();
    draft.end = "00:00:10.001".into();
    assert!(draft.resolve(480000).is_err());
    draft.end = "00:00:05.005".into();
    let (trim, len) = draft.resolve(480000).unwrap();
    assert_eq!(
        trim,
        Trim {
            start_ms: 2250,
            end_ms: Some(5005)
        }
    );
    assert_eq!(len, 2755 * 48);
    assert!(draft.saved.full());
}

#[test]
fn trial_is_scoped_to_the_unlocked_source_and_never_changes_its_saved_range() {
    use orange_program::scene::{
        Input, Scene,
        media::{Format, MediaFile},
    };
    let mut scene = Scene::new(7, "A".into());
    let original = Clip::new(MediaFile {
        format: Format::Wav,
        digest: "a".repeat(64),
    });
    let id = scene
        .add(Input::Media {
            clip: original.clone(),
        })
        .unwrap();
    let trial = Trim {
        start_ms: 120,
        end_ms: Some(1240),
    };
    let open = || {
        let mut d = Draft::new((scene.id, id), &original);
        d.trial = Some(trial);
        Editor(Some(d))
    };
    let mut editor = open();
    let (target, clip) = editor.trial_clip(&scene).unwrap();
    assert_eq!(target, id);
    assert!(clip.repeat);
    assert_eq!(clip.trim, trial);
    assert_eq!(scene.clips().next().unwrap().1, &original);
    editor.stop_trial();
    assert!(editor.active().is_none() && editor.0.is_some());
    for action in ["scene", "layer", "file", "trim", "lock", "delete"] {
        let mut edited = scene.clone();
        let mut editor = open();
        let Input::Media { clip } = &mut edited.layers[0].input else {
            unreachable!()
        };
        match action {
            "scene" => edited.id += 1,
            "layer" => edited.layers[0].id += 1,
            "file" => clip.file.digest = "b".repeat(64),
            "trim" => clip.trim.start_ms = 40,
            "lock" => edited.layers[0].locked = true,
            "delete" => edited.layers.clear(),
            _ => unreachable!(),
        }
        assert!(editor.trial_clip(&edited).is_none(), "{action}");
        assert!(editor.trial_clip(&scene).is_none());
    }
}

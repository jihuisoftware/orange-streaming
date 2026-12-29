#[cfg(windows)]
use crate::room::{Room, RoomStore};
use eframe::egui;
pub(crate) mod captions;
pub(crate) mod gestures;
pub(crate) mod handback;
mod materials;
pub(crate) mod reuse;
use orange_program::rundown::{AfterInsert, Kind, Rundown, Segment};

#[derive(Default)]
pub struct Editor {
    changes: reuse::Changes,
    captions: captions::Editor,
    materials: materials::Materials,
    show_materials: bool,
    index: usize,
    undo: Option<(usize, Segment)>,
    #[cfg(windows)]
    status: String,
}
#[cfg(windows)]
pub enum Audition {
    Speak(String),
    Stop,
}
impl Editor {
    #[cfg(windows)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut RoomStore,
        room: &mut Room,
        playing: bool,
    ) -> Option<Audition> {
        let mut audition = None;
        let reused = self.reuse(ui, &mut room.opening, &mut room.rundown);
        if self.edit(ui, &mut room.rundown, Some(playing), &mut |text| {
            audition = Some(match text {
                Some(line) => Audition::Speak(line),
                None => Audition::Stop,
            })
        }) || reused
        {
            self.status = match store.save(room) {
                Ok(()) => format!("已保存 · 草稿版本 {}", room.revision),
                Err(e) => format!("草稿未保存：{e}"),
            };
        }
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
        audition
    }
    pub fn edit(
        &mut self,
        ui: &mut egui::Ui,
        sheet: &mut Rundown,
        playing: Option<bool>,
        audition: &mut impl FnMut(Option<String>),
    ) -> bool {
        let mut changed = false;
        ui.heading("节目编排");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.show_materials, false, "播报顺序");
            ui.selectable_value(&mut self.show_materials, true, "商品与知识");
        });
        if self.show_materials {
            return self.materials.show(ui, sheet);
        }
        if playing.is_some() {
            ui.label("房间开场词先播一次，随后按列表顺序播出。开播后编辑的是下一场草稿。");
        }
        changed |= ui
            .checkbox(&mut sheet.show_captions, "画面显示播报字幕和商品段标题")
            .changed();
        changed |= self.captions.show(ui, sheet, self.index);
        changed |= gestures::edit(ui, None, &mut sheet.opening_gestures);
        changed |= ui
            .checkbox(&mut sheet.review_answers, "本场模型回答须人工确认后播出")
            .changed();
        ui.horizontal_wrapped(|ui| {
            changed |= ui.checkbox(&mut sheet.looping, "循环节目段落").changed();
            ui.label("插播结束");
            egui::ComboBox::from_id_salt("script-return-policy")
                .selected_text(match sheet.after_insert {
                    AfterInsert::Continue => "接续当前段",
                    AfterInsert::Next => "进入下一段",
                })
                .show_ui(ui, |ui| {
                    changed |= ui
                        .selectable_value(
                            &mut sheet.after_insert,
                            AfterInsert::Continue,
                            "接续当前段",
                        )
                        .changed();
                    changed |= ui
                        .selectable_value(&mut sheet.after_insert, AfterInsert::Next, "进入下一段")
                        .changed();
                });
            ui.label("插播等待上限");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut sheet.insert_wait_secs)
                        .range(5..=180)
                        .suffix(" 秒"),
                )
                .changed();
        });
        ui.separator();
        ui.horizontal(|ui| {
            if sheet.items.is_empty() && ui.button("使用示例节目").clicked() {
                sheet.items = [
                    (
                        Kind::Narration,
                        "工作室介绍",
                        "欢迎来到动物主播工作室。今天可以跟我们的主持人聊天，或者听一段节目介绍。",
                    ),
                    (
                        Kind::Interaction,
                        "观众互动",
                        "你希望下一段聊什么？请把问题交给现场运营人员，我们来一起回答。",
                    ),
                    (Kind::Closing, "结束语", "谢谢你来到直播间，我们下次再见。"),
                ]
                .map(|(kind, title, text)| Segment {
                    gestures: Vec::new(),
                    kind,
                    title: title.into(),
                    text: text.into(),
                })
                .into();
                self.index = 0;
                changed = true;
            }
            if ui
                .add_enabled(
                    sheet.items.len() < Rundown::MAX,
                    egui::Button::new("添加段落"),
                )
                .clicked()
            {
                self.index = sheet.items.len();
                sheet.items.push(Segment {
                    gestures: Vec::new(),
                    title: format!("段落 {}", self.index + 1),
                    text: String::new(),
                    kind: Kind::Narration,
                });
                changed = true;
            }
            if ui
                .add_enabled(
                    self.undo.is_some() && sheet.items.len() < Rundown::MAX,
                    egui::Button::new("撤销移除"),
                )
                .clicked()
                && let Some((index, segment)) = self.undo.take()
            {
                self.index = index.min(sheet.items.len());
                sheet.items.insert(self.index, segment);
                changed = true;
            }
        });
        self.index = self.index.min(sheet.items.len().saturating_sub(1));
        ui.columns(2, |columns| {
            for (i, item) in sheet.items.iter().enumerate() {
                columns[0].selectable_value(
                    &mut self.index,
                    i,
                    format!("{}　{}　{}", i + 1, item.kind.label(), item.title),
                );
            }
            if let Some(item) = sheet.items.get_mut(self.index) {
                let ui = &mut columns[1];
                ui.label("段落标题");
                changed |= ui
                    .add(egui::TextEdit::singleline(&mut item.title).char_limit(80))
                    .changed();
                egui::ComboBox::from_label("类型")
                    .selected_text(item.kind.label())
                    .show_ui(ui, |ui| {
                        for kind in Kind::ALL {
                            changed |= ui
                                .selectable_value(&mut item.kind, kind, kind.label())
                                .changed();
                        }
                    });
                ui.label("播报台词");
                changed |= ui
                    .add(
                        egui::TextEdit::multiline(&mut item.text)
                            .desired_rows(6)
                            .desired_width(f32::INFINITY)
                            .char_limit(2000),
                    )
                    .changed();
                changed |= gestures::edit(ui, Some(self.index), &mut item.gestures);
                if let Some(playing) = playing {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !item.text.trim().is_empty(),
                                egui::Button::new("试听本段"),
                            )
                            .clicked()
                        {
                            audition(Some(item.text.clone()));
                        }
                        if ui
                            .add_enabled(playing, egui::Button::new("停止试听"))
                            .clicked()
                        {
                            audition(None);
                        }
                    });
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(self.index > 0, egui::Button::new("上移"))
                        .clicked()
                    {
                        sheet.items.swap(self.index, self.index - 1);
                        self.index -= 1;
                        changed = true;
                    }
                    if ui
                        .add_enabled(
                            self.index + 1 < sheet.items.len(),
                            egui::Button::new("下移"),
                        )
                        .clicked()
                    {
                        sheet.items.swap(self.index, self.index + 1);
                        self.index += 1;
                        changed = true;
                    }
                    if ui.button("移除本段").clicked() {
                        self.undo = Some((self.index, sheet.items.remove(self.index)));
                        changed = true;
                    }
                });
            } else {
                columns[0].label("尚未编排段落，可添加一段讲解词。");
            }
        });
        if let Err(e) = sheet.validate(true) {
            ui.label(e);
        }
        changed
    }
}

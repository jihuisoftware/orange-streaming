//! The library cannot take a scene, start a vote or choose a chat feed.
use super::*;
use orange_program::scene::Input;

impl Question {
    fn describe(&self, ui: &mut egui::Ui, scenes: &[Scene], cards: &CardLibrary) -> bool {
        ui.strong(format!("{} · {} 秒", self.question, self.seconds));
        let mut valid = true;
        for (i, choice) in self.choices.iter().enumerate() {
            let mut text = format!("{}. {}", i + 1, choice.label);
            if let Some(link) = &choice.scene {
                match link.resolve(scenes) {
                    Ok(scene) => {
                        text.push_str(&format!(" → #{} {}", scene.id, scene.name));
                        if !scene.bindings().is_empty() {
                            text.push_str("（预览时可能采集设备）");
                        }
                    }
                    Err(_) => {
                        valid = false;
                        text.push_str(&format!(" → #{} 场景不匹配", link.scene_id));
                    }
                }
            }
            if let Some(key) = choice.card_sha256 {
                if let Some((j, card)) = cards.find(key.0) {
                    text.push_str(&format!(
                        " → 信息卡 {}",
                        crate::production::playlist::card_label(j, card)
                    ));
                } else {
                    valid = false;
                    text.push_str(" → 信息卡不匹配");
                }
            }
            ui.label(text);
        }
        valid
    }
}

impl Library {
    pub(crate) fn prepare(&mut self, ui: &mut egui::Ui, saved: &[Scene]) {
        egui::CollapsingHeader::new("投票题单")
            .id_salt("prepare-polls")
            .show(ui, |ui| {
                ui.weak("开播前准备问题，开播后在「观众投票」中选题。关闭房间前请另存题单。");
                // Do not carry local device targets from the prep form into a show.
                let mut scenes = saved.to_vec();
                for scene in &mut scenes {
                    for layer in &mut scene.layers {
                        if let Input::Capture { target, .. } = &mut layer.input {
                            *target = None;
                        }
                    }
                }
                let mut draft = std::mem::take(&mut self.draft);
                self.show(ui, &mut draft, &scenes, false);
                self.draft = draft;
            });
    }

    fn import_preview(&mut self, ui: &mut egui::Ui, scenes: &[Scene]) {
        let book = self.pending.as_ref().unwrap();
        let (links, missing_scenes) = book.links(scenes);
        let (card_links, missing_cards) = book.card_links(&self.cards);
        let missing = missing_scenes + missing_cards;
        let fits = book.questions.len() + self.book.questions.len() <= LIMIT;
        ui.strong(format!(
            "核对题单 · {} 题 · {links} 个场景关联",
            book.questions.len()
        ));
        if card_links > 0 {
            ui.weak(format!(
                "{card_links} 个信息卡关联。请核对本房间已保存卡组。"
            ));
        }
        egui::ScrollArea::vertical()
            .max_height(215.)
            .id_salt("pending-questions")
            .show(ui, |ui| {
                for (i, entry) in book.questions.iter().enumerate() {
                    ui.label(format!("第 {} 题", i + 1));
                    entry.describe(ui, scenes, &self.cards);
                    ui.separator();
                }
            });
        if !fits {
            ui.colored_label(ui.visuals().warn_fg_color, FULL);
        } else if missing > 0 {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{missing} 个关联不匹配。仅追加题目会移除本次导入的所有关联。"),
            );
        }
        let mut choice = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(fits && missing == 0, egui::Button::new("确认追加题单"))
                .clicked()
            {
                choice = Some(false);
            }
            if links + card_links > 0
                && ui
                    .add_enabled(fits, egui::Button::new("仅追加题目"))
                    .clicked()
            {
                choice = Some(true);
            }
            if ui.button("取消追加").clicked() {
                self.pending = None;
            }
        });
        if let Some(text_only) = choice
            && let Some(incoming) = self.pending.take()
            && let Err(msg) = self.install(incoming, scenes, text_only)
        {
            self.note = msg;
        }
    }

    fn confirm_edit(&mut self, ui: &mut egui::Ui, scenes: &[Scene]) {
        let Some(action) = self.confirm.as_ref() else {
            return;
        };
        let current = &self.book.questions[self.selected];
        ui.strong(format!("已选第 {} 题", self.selected + 1));
        current.describe(ui, scenes, &self.cards);
        let (label, valid) = match action {
            Action::Remove => ("确认移除本题", true),
            Action::Replace(entry) => {
                ui.separator();
                ui.label("替换为");
                ("确认替换本题", entry.describe(ui, scenes, &self.cards))
            }
        };
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(valid, egui::Button::new(label)).clicked() {
                match self.confirm.take().unwrap() {
                    Action::Remove => {
                        self.book.questions.remove(self.selected);
                        self.selected = self
                            .selected
                            .min(self.book.questions.len().saturating_sub(1));
                        self.changed("已移除所选题目。");
                    }
                    Action::Replace(entry) => {
                        self.book.questions[self.selected] = entry;
                        self.changed("已替换所选题目。");
                    }
                }
            }
            if ui.button("保留本题").clicked() {
                self.confirm = None;
            }
        });
    }

    pub(super) fn move_to(&mut self, to: usize) {
        self.book.questions.swap(self.selected, to);
        self.selected = to;
        self.changed("已调整顺序。");
    }

    fn list(&mut self, ui: &mut egui::Ui, form: &mut Form, scenes: &[Scene], live: bool) -> bool {
        let total = self.book.questions.len();
        if total == 0 {
            return false;
        }
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("pick-question")
                .selected_text(format!("第 {} 题 / {total}", self.selected + 1))
                .show_ui(ui, |ui| {
                    for (i, q) in self.book.questions.iter().enumerate() {
                        ui.selectable_value(
                            &mut self.selected,
                            i,
                            format!("{}. {}", i + 1, q.question),
                        );
                    }
                });
            if ui
                .add_enabled(self.selected > 0, egui::Button::new("上一题"))
                .clicked()
            {
                self.selected -= 1;
            }
            if ui
                .add_enabled(self.selected + 1 < total, egui::Button::new("下一题"))
                .clicked()
            {
                self.selected += 1;
            }
        });
        let q = &self.book.questions[self.selected];
        let valid = q.describe(ui, scenes, &self.cards);
        let linked = q
            .choices
            .iter()
            .any(|c| c.scene.is_some() || c.card_sha256.is_some());
        ui.weak(if live {
            "填入会替换本轮草稿，保留当前聊天室选择。仍需预览和确认上屏。"
        } else {
            "填入会替换下方编辑区，题单内容不变。"
        });
        let mut plain = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    valid,
                    egui::Button::new(if live {
                        "填入本轮草稿"
                    } else {
                        "填入编辑区"
                    }),
                )
                .clicked()
            {
                plain = Some(false);
            }
            if linked && ui.button("仅填入文字和时长").clicked() {
                plain = Some(true);
            }
        });
        if let Some(plain) = plain {
            match q.fill(form, scenes, &self.cards, plain) {
                Ok(()) => {
                    self.note = "已填入，请核对选项、场景和信息卡。";
                    return live;
                }
                Err(msg) => self.note = msg,
            }
        }
        if !live {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(self.selected > 0, egui::Button::new("题目上移"))
                    .clicked()
                {
                    self.move_to(self.selected - 1);
                }
                if ui
                    .add_enabled(self.selected + 1 < total, egui::Button::new("题目下移"))
                    .clicked()
                {
                    self.move_to(self.selected + 1);
                }
                if ui.button("移除本题…").clicked() {
                    self.confirm = Some(Action::Remove);
                }
            });
        }
        false
    }

    pub(in crate::production::chat::cards::poll) fn show(
        &mut self,
        ui: &mut egui::Ui,
        form: &mut Form,
        scenes: &[Scene],
        live: bool,
    ) -> bool {
        if self.busy(ui) {
            return false;
        }
        if live {
            self.confirm = None;
        }
        if self.pending.is_some() {
            self.import_preview(ui, scenes);
            return false;
        }
        if self.confirm.is_some() {
            self.confirm_edit(ui, scenes);
            return false;
        }
        let total = self.book.questions.len();
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("投票题单 · {total}/{LIMIT} 题"));
            if self.dirty {
                ui.colored_label(ui.visuals().warn_fg_color, "题单未另存");
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("打开题单…").clicked() {
                self.start(ui.ctx(), false);
            }
            if ui
                .button("宠物街回应题单示例")
                .on_hover_text("请先在信息卡编排里载入并保存「宠物街回应卡示例」。")
                .clicked()
            {
                match file::decode(ANSWERS) {
                    Ok(book) => self.pending = Some(book),
                    Err(e) => self.note = e,
                }
            }
            if ui.button("宠物街题单示例").clicked() {
                match file::decode(EXAMPLE) {
                    Ok(book) => self.pending = Some(book),
                    Err(e) => self.note = e,
                }
            }
            if ui
                .add_enabled(total > 0, egui::Button::new("另存题单…"))
                .clicked()
            {
                self.start(ui.ctx(), true);
            }
        });
        if self.file.is_some() || self.pending.is_some() {
            return false;
        }
        ui.weak("文件只含题目、选项、时长与可选的场景编号、场景和信息卡摘要。请勿填入个人信息。");
        if self.list(ui, form, scenes, live) {
            return true;
        }
        if !live {
            ui.separator();
            ui.strong("编辑区");
            form.fields(ui, scenes, &self.cards);
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(total < LIMIT, egui::Button::new("加入题单"))
                .clicked()
                && let Err(e) = self.append(form, scenes)
            {
                self.note = e;
            }
            if !live && total > 0 && ui.button("替换所选题目…").clicked() {
                match Question::from_form(form, scenes, &self.cards) {
                    Ok(q) => self.confirm = Some(Action::Replace(q)),
                    Err(e) => self.note = e,
                }
            }
        });
        if !self.note.is_empty() {
            ui.label(self.note);
        }
        false
    }
}

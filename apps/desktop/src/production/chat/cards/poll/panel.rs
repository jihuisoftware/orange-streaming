use super::*;
use crate::relay::scenes::Editor;
use orange_program::scene::card::{TITLE_LIMIT, poll::MAX_CHOICES};

impl Form {
    fn show(&mut self, ui: &mut egui::Ui, sources: &Sources, s: &Value, editor: &mut Editor) {
        if local(s) {
            ui.weak("仅录像排练 · 可手动模拟投票。画面和场次记录将标为模拟。");
        } else {
            ui.weak("请先在「观众评论」连接聊天室。可同时统计多路，每路每个账号只计第一张有效票。");
            for (&id, src) in sources {
                if src.feed.is_some() {
                    let mut include = !self.excluded.contains(&id);
                    let status = if src.reading && connection(s, id).is_some() {
                        "正在读取"
                    } else {
                        "未就绪"
                    };
                    if ui
                        .checkbox(
                            &mut include,
                            format!("目标 {id} · {} · {status}", src.platform.name()),
                        )
                        .changed()
                    {
                        if include {
                            self.excluded.remove(&id);
                        } else {
                            self.excluded.insert(id);
                        }
                    }
                }
            }
        }
        let (book, scenes) = editor.poll_collection();
        self.fields(ui, scenes, &book.cards);
    }
    pub(super) fn fields(
        &mut self,
        ui: &mut egui::Ui,
        scenes: &[orange_program::scene::Scene],
        cards: &crate::production::playlist::CardLibrary,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.label("问题");
            if ui.button("宠物街示例").clicked() {
                let sample = Self::example();
                self.question = sample.question;
                self.choices = sample.choices;
                self.routes = Default::default();
                self.cards = Default::default();
            }
        });
        ui.add(
            egui::TextEdit::singleline(&mut self.question)
                .char_limit(TITLE_LIMIT)
                .hint_text("例如，下一站去看谁？")
                .desired_width(f32::INFINITY),
        );
        for (i, choice) in self.choices.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("{}.", i + 1));
                if ui
                    .add(
                        egui::TextEdit::singleline(choice)
                            .char_limit(6)
                            .hint_text("选项，最多 6 字")
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    self.routes.clear(i);
                    self.cards.0[i] = None;
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.choices.len() < MAX_CHOICES,
                    egui::Button::new("增加选项"),
                )
                .clicked()
            {
                self.choices.push(String::new());
            }
            if ui
                .add_enabled(self.choices.len() > 2, egui::Button::new("移除末项"))
                .clicked()
            {
                self.choices.pop();
                self.routes.clear(self.choices.len());
                self.cards.0[self.choices.len()] = None;
            }
            ui.label("投票时长");
            ui.add(
                egui::DragValue::new(&mut self.seconds)
                    .range(10..=120)
                    .suffix(" 秒"),
            );
        });
        self.routes.edit(ui, &self.choices, scenes);
        self.cards.edit(ui, &self.choices, cards);
    }
}

impl Review {
    fn show(&self, ui: &mut egui::Ui, s: &Value) {
        self.preview.draw(ui);
        ui.strong(&self.preview.spec.title);
        ui.label(&self.preview.spec.text);
        ui.label(format!("显示 {} 秒", self.board.seconds));
        if let Some(c) = &self.board.continuation {
            ui.strong(format!(
                "第 {} 轮{} · 核对选项编号",
                c.round,
                c.kind.label()
            ));
            for (i, (old, label)) in c.originals.iter().zip(&self.board.choices).enumerate() {
                ui.label(format!("本轮 {} · {label}（首轮 {old}）", i + 1));
            }
            if self.board.counts.is_none() {
                ui.weak(
                    "沿用上一轮的评论来源和时长。新问题上屏后从零计票，请观众按本轮编号重新投票。",
                );
            }
        }
        if self.board.sources.is_empty() {
            ui.weak("本次为模拟投票，不接收真实评论。");
        } else {
            let targets = self
                .board
                .sources
                .iter()
                .map(|o| format!("#{}", o.target))
                .collect::<Vec<_>>()
                .join("、");
            ui.label(format!("统计目标 {targets}"));
        }
        if self.board.counts.is_none() {
            ui.weak("确认上屏后开始计票。撤下或替换提问卡会取消本轮，结果需另行核对才能上屏。");
        }
        if s["card"]["id"].is_string() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "确认后会替换当前信息卡或轮播卡组。",
            );
        }
    }
}

impl Round {
    fn label(&self, s: &Value) -> String {
        match self.phase {
            Phase::Starting(_) => "等待上屏".into(),
            Phase::Open => format!(
                "{} 票 · 剩余 {} 秒",
                self.totals.iter().sum::<u32>(),
                s["card"]["remaining_ms"]
                    .as_u64()
                    .unwrap_or_default()
                    .div_ceil(1000)
            ),
            Phase::Closing(_) => "正在结束".into(),
            Phase::Draining(at) => format!(
                "等待延迟评论 · {} 秒",
                DRAIN
                    .saturating_sub(at.elapsed())
                    .as_millis()
                    .div_ceil(1000)
            ),
            Phase::Closed => format!("已结束 · {} 票", self.totals.iter().sum::<u32>()),
            Phase::Posting(_) => "正在提交结果".into(),
        }
    }

    fn summary(&mut self, ui: &mut egui::Ui) {
        if let Some(c) = &self.board.continuation {
            ui.strong(format!("第 {} 轮{}", c.round, c.kind.label()));
        }
        ui.strong(&self.board.question);
        let total = self.totals.iter().sum::<u32>();
        let top = self.totals.iter().copied().max().unwrap_or(0);
        let tie = self.totals.iter().filter(|v| **v == top).count() > 1;
        for i in 0..self.totals.len() {
            let n = self.totals[i];
            let share = n as f32 / total.max(1) as f32;
            let leader = if n > 0 && n == top {
                if tie {
                    " · 并列领先"
                } else {
                    " · 领先"
                }
            } else {
                ""
            };
            ui.label(format!(
                "{}. {}   {} 票 · {:.0}%{leader}",
                i + 1,
                self.board.choices[i],
                n,
                100. * share
            ));
            ui.add(egui::ProgressBar::new(share).desired_height(5.));
        }
        for (origin, counts) in self.board.sources.iter().zip(&self.per_target) {
            let label = counts
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(" / ");
            ui.weak(format!("目标 {} · 按选项顺序 {label}", origin.target));
        }
        if self.phase == Phase::Open && self.board.sources.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for i in 0..self.totals.len() {
                    if ui.button(format!("模拟投 {}", i + 1)).clicked() {
                        self.simulate(i);
                    }
                }
            });
        }
    }
}

impl Panel {
    pub(in crate::production::chat) fn show(
        &mut self,
        ui: &mut egui::Ui,
        sources: &mut Sources,
        s: &Value,
        send: &mut impl FnMut(Value) -> bool,
        ready: bool,
        editor: &mut Editor,
    ) {
        if s["card"]["poll_version"] != 1 || (!local(s) && sources.is_empty()) {
            self.browsing = false;
            self.followup = None;
            return;
        }
        let heading = if let Some(round) = &self.round {
            format!("观众投票 · {}", round.label(s))
        } else if !self.note.is_empty() {
            "观众投票 · 请查看提示".into()
        } else {
            "观众投票".into()
        };
        let panel = egui::CollapsingHeader::new(heading)
            .id_salt("studio-audience-poll")
            .show(ui, |ui| {
                if self.followup.is_some() {
                    self.draw_followup(
                        ui,
                        sources,
                        s,
                        &editor.poll_collection().0.cards,
                        ready,
                        send,
                    );
                } else if let Some(review) = &self.review {
                    review.show(ui, s);
                    self.form.routes.describe(ui, &review.board);
                    review
                        .cards
                        .describe(ui, &review.board, &editor.poll_collection().0.cards);
                    let label = match (&review.board.counts, &review.board.continuation) {
                        (Some(_), _) => "确认发布投票结果",
                        (None, Some(c)) if c.kind == Next::Runoff => "确认上屏并开始加赛",
                        (None, Some(_)) => "确认上屏并开始重投",
                        (None, None) => "确认上屏并开始投票",
                    };
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(ready, egui::Button::new(label)).clicked() {
                            if let Err(msg) = self.submit(sources, s, &mut *send) {
                                self.note = msg.into();
                            }
                        } else if ui.button("返回").clicked() {
                            self.review = None;
                        }
                    });
                } else {
                    let mut preview = Some("预览投票");
                    let mut followup = false;
                    let ready = ready && self.pending_card.is_none();
                    let mut next = None;
                    if let Some(round) = &mut self.round {
                        round.summary(ui);
                        preview = None;
                        if round.phase == Phase::Closed {
                            self.form
                                .routes
                                .offer(ui, &round.board, &round.totals, editor);
                            followup = round.offer_card(
                                ui,
                                &editor.poll_collection().0.cards,
                                ready && self.hiding.is_none(),
                            );
                            if s["card"]["poll_continuations"] == true {
                                let enabled = ready && self.hiding.is_none();
                                let top = round.totals.iter().copied().max().unwrap_or(0);
                                let tied = top > 0
                                    && round.totals.iter().filter(|&&n| n == top).count() > 1;
                                ui.horizontal_wrapped(|ui| {
                                    if tied
                                        && ui
                                            .add_enabled(enabled, egui::Button::new("预览并列加赛"))
                                            .clicked()
                                    {
                                        next = Some(Next::Runoff);
                                    }
                                    if ui
                                        .add_enabled(enabled, egui::Button::new("预览重新投票"))
                                        .clicked()
                                    {
                                        next = Some(Next::Repeat);
                                    }
                                });
                            }
                            if s["card"]["id"] == round.id {
                                ui.weak("结果正在显示。如需停止显示，请在直播信息卡中撤下。");
                            } else {
                                preview = Some("预览投票结果");
                            }
                            if ui.button("结束本轮并返回编辑").clicked() {
                                self.cancel(sources, "");
                            }
                        } else if !matches!(round.phase, Phase::Posting(_)) {
                            if round.phase == Phase::Open
                                && ui.button("提前结束投票").clicked()
                                && let Err(e) = round.finish_early(sources, &mut *send)
                            {
                                self.note = e.into();
                            }
                            if ui.button("取消投票并清空").clicked() {
                                self.cancel(sources, "");
                            }
                        }
                    } else {
                        if self.browsing {
                            if ui.button("返回投票草稿").clicked() {
                                self.browsing = false;
                                return;
                            }
                            let (library, scenes) = editor.poll_collection();
                            if library.show(ui, &mut self.form, scenes, true) {
                                self.browsing = false;
                                self.note.clear();
                            }
                            return;
                        }
                        if ui.button("从题单选题…").clicked() {
                            self.browsing = true;
                            self.note.clear();
                            return;
                        }
                        self.form.show(ui, sources, s, editor);
                    }
                    if followup {
                        if let Err(e) = self.preview_followup(
                            ui.ctx(),
                            sources,
                            s,
                            &editor.poll_collection().0.cards,
                        ) {
                            self.note = e.into();
                        }
                    } else if let Some(kind) = next {
                        if let Err(e) = self.prepare_review(ui.ctx(), sources, s, Some(kind)) {
                            self.note = e.into();
                        }
                    } else if let Some(text) = preview
                        && ui
                            .add_enabled(ready && self.hiding.is_none(), egui::Button::new(text))
                            .clicked()
                        && let Err(e) = self.preview(ui.ctx(), sources, s)
                    {
                        self.note = e.into();
                    }
                }
                if !self.note.is_empty() {
                    ui.colored_label(ui.visuals().warn_fg_color, &self.note);
                }
            });
        if panel.body_returned.is_none() {
            self.browsing = false;
            self.review = None;
            self.followup = None;
        }
    }
}

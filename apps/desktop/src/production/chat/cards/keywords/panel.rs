use super::*;

fn routes(feeds: &[Feed]) -> String {
    feeds
        .iter()
        .map(|f| super::super::super::rehearsal::label(f.target))
        .collect::<Vec<_>>()
        .join("、")
}

impl Selection {
    fn edit(&mut self, ui: &mut egui::Ui, sources: &Sources, s: &Value, cards: &CardLibrary) {
        ui.weak("仅在本场为新评论显示已核对的固定回复。整条评论须与卡片标题或其他触发词匹配，忽略首尾空白和英文字母大小写。不会朗读、调用模型或向平台发消息。");
        if s["destinations"].as_array().is_some_and(Vec::is_empty) {
            self.targets = BTreeSet::from([0]);
            ui.strong("模拟评论 · 仅录像排练");
        } else {
            self.targets
                .retain(|id| *id != 0 && sources.contains_key(id));
            ui.horizontal_wrapped(|ui| {
                ui.label("来源");
                for (&target, src) in sources {
                    if target == 0 {
                        continue;
                    }
                    let mut chosen = self.targets.contains(&target);
                    let label = format!("目标 {target} · {}", src.platform.name());
                    if ui
                        .add_enabled(
                            chosen || Feed::read(sources, s, target).is_some(),
                            egui::Checkbox::new(&mut chosen, label),
                        )
                        .changed()
                    {
                        if chosen {
                            self.targets.insert(target);
                        } else {
                            self.targets.remove(&target);
                        }
                    }
                }
            });
        }
        if cards.rows().is_empty() {
            ui.weak("请先在「信息卡编排」保存本房间卡组。可用「宠物街回应卡示例」排练。");
        }
        self.cards.retain(|key| cards.find(*key).is_some());
        self.reactions.retain(|key, _| self.cards.contains(key));
        self.aliases.retain(|key, _| self.cards.contains(key));
        let presenter = Presenter::read(s);
        ui.weak("选择关键词 · 标题只用于匹配。仅显示固定回复标题和卡片正文，保留颜色、位置、方向和时长。");
        let mut seen = BTreeSet::new();
        for (key, card) in cards.rows() {
            if !seen.insert(*key) {
                continue;
            }
            let mut chosen = self.cards.contains(key);
            let label = format!(
                "{} · {} 秒{}",
                card.title,
                card.seconds,
                card.motion_label()
            );
            if ui
                .checkbox(&mut chosen, label)
                .on_hover_text(&card.text)
                .changed()
            {
                if chosen {
                    self.cards.insert(*key);
                } else {
                    self.cards.remove(key);
                    self.reactions.remove(key);
                    self.aliases.remove(key);
                }
            }
            if chosen {
                phrases::editor(ui, key, card, self.aliases.entry(*key).or_default());
            }
            if chosen && (presenter.is_some() || self.reactions.contains_key(key)) {
                ui.push_id(key, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let mut action = self.reactions.get(key).copied();
                        ui.selectable_value(&mut action, None, "仅显示卡片");
                        for a in [Action::Greet, Action::Blink] {
                            if presenter.is_some_and(|p| p.supports(a)) {
                                ui.selectable_value(
                                    &mut action,
                                    Some(a),
                                    format!("回应时{}", a.label()),
                                );
                            }
                        }
                        if let Some(a) = action {
                            self.reactions.insert(*key, a);
                            if !presenter.is_some_and(|p| p.supports(a)) {
                                ui.colored_label(ui.visuals().warn_fg_color, "所选动作已不可用");
                            }
                        } else {
                            self.reactions.remove(key);
                        }
                    });
                });
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("间隔");
            ui.add(
                egui::DragValue::new(&mut self.limits.seconds)
                    .range(5..=300)
                    .suffix(" 秒"),
            );
            ui.label("最多提交");
            ui.add(
                egui::DragValue::new(&mut self.limits.attempts)
                    .range(1..=100)
                    .suffix(" 次"),
            );
            ui.label("授权");
            ui.add(
                egui::DragValue::new(&mut self.limits.minutes)
                    .range(1..=60)
                    .suffix(" 分钟"),
            );
        });
        ui.weak(
            "每路每个账号限一次。不排队，不抢占信息卡。结束投票、场景轮播和当前信息卡后再启用。",
        );
    }
}

impl Panel {
    fn controls(
        &mut self,
        ui: &mut egui::Ui,
        sources: &Sources,
        s: &Value,
        cards: &CardLibrary,
        free: bool,
    ) {
        if let Some(review) = &mut self.review {
            let current = self.selected.plan(sources, s, cards);
            if !free || current.as_ref() != Ok(&review.plan) {
                self.review = None;
                self.note = "来源、触发词、卡组或节目已变化，请重新核对。".into();
                return;
            }
            let plan = &review.plan;
            let rule = &plan.rules[review.index];
            ui.strong(format!(
                "第 {} / {} 张 · 关键词「{}」",
                review.index + 1,
                plan.rules.len(),
                rule.word
            ));
            for (i, word) in rule.aliases.iter().enumerate() {
                ui.label(format!("其他触发词 {} · {word}", i + 1));
            }
            ui.label(format!("{} · {} 秒", rule.spec.title, rule.spec.seconds));
            ui.label(&rule.spec.text);
            if let Some(action) = rule.action {
                ui.strong(format!("角色动作 · {}", action.label()));
                ui.label("回复上屏时尝试一次，手动与节目单动作优先。撤下回复会结束关联动作。净版录像也可能录到角色动作。");
            } else if plan.presenter.is_some() {
                ui.weak("仅显示卡片");
            }
            review.image.draw_animated(ui);
            let mut next = review.index;
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(next > 0, egui::Button::new("上一条回应"))
                    .clicked()
                {
                    next -= 1;
                }
                if ui
                    .add_enabled(next + 1 < plan.rules.len(), egui::Button::new("下一条回应"))
                    .clicked()
                {
                    next += 1;
                }
                ui.weak(format!(
                    "已核对 {} / {}",
                    review.visited.iter().filter(|v| **v).count(),
                    plan.rules.len()
                ));
            });
            ui.strong(format!(
                "{} · 每 {} 秒最多一次 · 共 {} 次 · {} 分钟",
                routes(&plan.feeds),
                plan.limits.seconds,
                plan.limits.attempts,
                plan.limits.minutes
            ));
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "启用后无需逐条确认。折叠面板后仍可触发。切场、进入备用或所选评论来源变化时停止。",
            );
            if next != review.index {
                if let Err(e) = review.page(ui.ctx(), next) {
                    self.note = e.into();
                }
                return;
            }
            let complete = review.visited.iter().all(|v| *v);
            if ui
                .add_enabled(complete, egui::Button::new("确认本场自动显示已核对回复"))
                .clicked()
            {
                let review = self.review.take().unwrap();
                match current.and_then(|p| review.confirm(p, sources)) {
                    Ok(a) => {
                        self.active = Some(a);
                        self.note.clear();
                    }
                    Err(e) => self.note = e.into(),
                }
            } else if ui.button("返回关键词设置").clicked() {
                self.review = None;
            }
        } else {
            if self
                .phrases
                .show(ui, cards, &mut self.selected, &mut self.note)
            {
                return;
            }
            self.selected.edit(ui, sources, s, cards);
            phrases::try_message(ui, &self.selected, cards, &mut self.trial);
            if ui
                .add_enabled(free, egui::Button::new("核对关键词回应…"))
                .clicked()
            {
                match self
                    .selected
                    .plan(sources, s, cards)
                    .and_then(|plan| Review::new(ui.ctx(), plan))
                {
                    Ok(r) => {
                        self.trial.clear();
                        self.review = Some(r);
                        self.note.clear();
                    }
                    Err(e) => self.note = e.into(),
                }
            }
        }
    }

    pub(in crate::production::chat) fn show(
        &mut self,
        ui: &mut egui::Ui,
        sources: &mut Sources,
        s: &Value,
        cards: &CardLibrary,
        free: bool,
        send: &mut impl FnMut(Value) -> bool,
    ) {
        if let Some(active) = &self.active {
            let plan = &active.plan;
            let left = active.remaining();
            ui.strong(format!(
                "关键词回应已启用 · {} · 已提交 {}/{} · 剩余 {} 秒",
                routes(&plan.feeds),
                active.used.len(),
                plan.limits.attempts,
                left
            ));
            if ui.button("停止关键词回应").clicked() {
                self.release(send);
                self.note = "已停止关键词回应。".into();
                return;
            }
            ui.weak("仅使用本次核对的版本，保存新卡组不会修改已启用的内容。");
            if plan.presenter.is_some() {
                let actions = plan
                    .rules
                    .iter()
                    .filter_map(|rule| Some(format!("{} · {}", rule.word, rule.action?.label())))
                    .collect::<Vec<_>>();
                ui.label(format!("形象互动　{}", actions.join("、")));
            }
            if plan.feeds[0].target == 0
                && let Some(src) = sources.get_mut(&0)
            {
                ui.horizontal_wrapped(|ui| {
                    for word in plan.rules.iter().flat_map(Rule::words) {
                        if ui.button(format!("模拟关键词 · {word}")).clicked() {
                            self.note = src
                                .simulate(word)
                                .err()
                                .unwrap_or("已加入模拟评论，每个模拟账号限回应一次。")
                                .into();
                        }
                    }
                });
            } else {
                ui.label(
                    plan.rules
                        .iter()
                        .flat_map(Rule::words)
                        .collect::<Vec<_>>()
                        .join("、"),
                );
            }
            if active.lease.as_ref().is_some_and(|l| !l.seen) {
                ui.weak("等待本次上屏确认，新的触发会跳过。");
            } else if !free || s["card"]["id"].is_string() {
                ui.weak("当前有其他操作或信息卡，新的触发会跳过。");
            } else if active.cooldown() > 0 {
                ui.weak(format!(
                    "间隔剩余 {} 秒，期间的评论不会排队。",
                    active.cooldown()
                ));
            } else {
                ui.weak("等待新的关键词评论。");
            }
        } else if s["card"]["keyword_version"] == 1 {
            let section = egui::CollapsingHeader::new("关键词回应")
                .id_salt("keyword-controls")
                .show(ui, |ui| self.controls(ui, sources, s, cards, free));
            if section.body_returned.is_none() {
                self.trial.clear();
                self.review = None;
            }
        } else {
            self.review = None;
        }
        if !self.note.is_empty() {
            ui.label(&self.note);
        }
    }
}

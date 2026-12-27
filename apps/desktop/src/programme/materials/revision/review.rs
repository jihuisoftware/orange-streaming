use eframe::egui;
use orange_program::{
    materials::{
        Card,
        revision::{Batch, Change, Choice, Decision, Row, Summary},
    },
    rundown::Rundown,
};

pub(super) enum Action {
    Wait,
    Cancel,
    Apply,
}

pub(super) struct Review {
    pub(super) batch: Batch,
    pub(super) decisions: Vec<Decision>,
    index: usize,
    search: String,
    changes_only: bool,
    confirm: bool,
}

fn label(change: Change) -> &'static str {
    match change {
        Change::New => "新增",
        Change::Same => "相同",
        Change::Update => "更新",
        Change::Conflict => "版本冲突",
    }
}
fn decision(choice: Choice) -> &'static str {
    match choice {
        Choice::Skip => "忽略",
        Choice::Draft => "待审核",
        Choice::Approve => "已核对",
    }
}
fn diff(ui: &mut egui::Ui, before: Option<&Card>, after: &Card) {
    let values = |c: &Card| {
        [
            c.code.clone(),
            c.kind.label().to_owned(),
            c.title.clone(),
            c.aliases.clone(),
            c.facts.clone(),
            c.script.clone(),
        ]
    };
    let left = before.map(values).unwrap_or_default();
    let right = values(after);
    let cell = |ui: &mut egui::Ui, value: &str| {
        if value.is_empty() {
            ui.weak("（空）");
        } else {
            ui.add(egui::Label::new(value).wrap());
        }
    };
    ui.columns(2, |cols| {
        cols[0].strong(match before {
            None => "本机无此条",
            Some(c) if c.approved => "本机 · 已审核",
            _ => "本机 · 待审核",
        });
        cols[1].strong("更新表");
    });
    for (i, name) in ["编号", "类型", "名称", "别名", "事实", "话术"]
        .into_iter()
        .enumerate()
    {
        ui.separator();
        if left[i] == right[i] && before.is_some() {
            ui.weak(format!("{name} · 未变"));
            cell(ui, &right[i]);
        } else {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "{name} · {}",
                    if before.is_some() {
                        "已变更"
                    } else {
                        "新增"
                    }
                ),
            );
            ui.columns(2, |cols| {
                cell(&mut cols[0], &left[i]);
                cell(&mut cols[1], &right[i]);
            });
        }
    }
}

fn review_row(ui: &mut egui::Ui, sheet: &Rundown, row: &Row, edit: &mut Decision, index: usize) {
    let old = row.current.map(|i| &sheet.materials.cards[i]);
    let card = &row.incoming;
    ui.strong(format!(
        "第 {} 条 · {} · {}",
        index + 1,
        label(row.change),
        card.code
    ));
    if row.change == Change::Conflict {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "原版本与本机不符，可能已被编辑、重新审核、移除或改号。请逐项比对后再决定。",
        );
    } else if !row.tracked && old.is_some() && row.change != Change::Same {
        ui.weak("此行未提供原版本，只能按编号核对。");
    }
    egui::ScrollArea::vertical()
        .id_salt(("catalogue-diff", index))
        .max_height(295.)
        .show(ui, |ui| diff(ui, old, card));
    if row.change == Change::Same {
        ui.weak("内容相同，保留本机审核状态。");
        return;
    }
    if row.change == Change::Conflict
        && ui
            .checkbox(&mut edit.conflict_checked, "我已核对本条版本冲突")
            .changed()
        && !edit.conflict_checked
    {
        edit.choose(Choice::Skip);
    }
    let allowed = row.change != Change::Conflict || edit.conflict_checked;
    ui.add_enabled_ui(allowed, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (choice, text) in [
                (Choice::Skip, "忽略本条"),
                (Choice::Draft, "采用为待审核"),
                (Choice::Approve, "本条已核对，审核通过"),
            ] {
                let valid = choice != Choice::Approve
                    || (!card.title.trim().is_empty() && !card.facts.trim().is_empty());
                if ui
                    .add_enabled(valid, egui::RadioButton::new(edit.choice == choice, text))
                    .clicked()
                {
                    edit.choose(choice);
                }
            }
        });
    });
    if edit.choice == Choice::Draft && old.is_some_and(|c| c.approved) {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "这条资料将退出可引用范围，重新审核后才能用于新场次问答。",
        );
    }
    if old.is_some_and(|c| {
        c.facts != card.facts && !card.script.trim().is_empty() && c.script == card.script
    }) {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "事实已变更，但话术未变。请确认价格、承诺和适用条件仍然准确。",
        );
    }
    if !row.matches.is_empty() {
        ui.weak("下列段落与原资料的标题、类型和话术完全相同。未勾选的段落仍按旧台词播报。");
        if row.ambiguous {
            ui.weak("原话术对应多条资料，请在「播报顺序」中手动处理。");
        }
        for &n in &row.matches {
            let mut sync = edit.replace.contains(&n);
            let enabled = !row.ambiguous
                && row.segment_changed
                && edit.choice == Choice::Approve
                && !card.script.trim().is_empty();
            if ui
                .add_enabled(
                    enabled,
                    egui::Checkbox::new(
                        &mut sync,
                        format!("替换第 {} 段 · {}", n + 1, sheet.items[n].title),
                    ),
                )
                .changed()
            {
                if sync {
                    edit.replace.insert(n);
                } else {
                    edit.replace.remove(&n);
                }
            }
        }
    } else if edit.choice == Choice::Approve && !card.script.trim().is_empty() {
        ui.checkbox(&mut edit.append, "将这条话术追加到节目单末尾");
    }
}

impl Review {
    pub(super) fn new(batch: Batch) -> Self {
        let index = batch
            .rows()
            .iter()
            .position(|r| r.change != Change::Same)
            .unwrap_or_default();
        let changes_only = batch.rows().iter().any(|r| r.change != Change::Same);
        let decisions = vec![Decision::default(); batch.rows().len()];
        Self {
            batch,
            decisions,
            index,
            search: String::new(),
            changes_only,
            confirm: false,
        }
    }

    fn summary(&self, ui: &mut egui::Ui, s: Summary) -> Action {
        ui.strong("确认资料和节目单更新");
        ui.label(format!(
            "新增 {} 条 · 更新 {} 条 · 审核通过 {} 条 · 退回待审核 {} 条",
            s.added, s.updated, s.approved, s.returned_to_draft
        ));
        ui.label(format!(
            "替换 {} 段 · 追加 {} 段 · 保留原台词 {} 段",
            s.replaced, s.appended, s.retained_copies
        ));
        egui::ScrollArea::vertical()
            .id_salt("catalogue-summary")
            .max_height(300.)
            .show(ui, |ui| {
                for (r, d) in self
                    .batch
                    .rows()
                    .iter()
                    .zip(&self.decisions)
                    .filter(|(_, d)| d.choice != Choice::Skip)
                {
                    ui.separator();
                    ui.label(format!(
                        "{} · {} · {} · {}",
                        label(r.change),
                        r.incoming.code,
                        r.incoming.title,
                        decision(d.choice)
                    ));
                    if d.append {
                        ui.strong("追加到节目单");
                    }
                    for n in &d.replace {
                        ui.strong(format!("替换第 {} 段", n + 1));
                    }
                }
            });
        ui.weak("只修改房间草稿。已开播的场次、开场词、信息卡和其他台词不会跟随修改。请在下一场开始前复核播报顺序。");
        if ui.button("应用到房间草稿").clicked() {
            Action::Apply
        } else {
            Action::Wait
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, sheet: &Rundown) -> Action {
        if self.confirm {
            if ui.button("返回核对").clicked() {
                self.confirm = false;
            }
            if ui.button("取消本次更新").clicked() {
                return Action::Cancel;
            }
            match self.batch.preview(sheet, &self.decisions) {
                Ok(s) => return self.summary(ui, s),
                Err(e) => {
                    ui.label(e);
                    self.confirm = false;
                    return Action::Wait;
                }
            }
        }
        let rows = self.batch.rows();
        let count = |k| rows.iter().filter(|r| r.change == k).count();
        ui.strong("核对资料更新");
        ui.label(format!(
            "新增 {} · 更新 {} · 版本冲突 {} · 相同 {} · 未列入 {} 条保留",
            count(Change::New),
            count(Change::Update),
            count(Change::Conflict),
            count(Change::Same),
            self.batch.absent
        ));
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("搜索编号或名称")
                    .char_limit(80)
                    .desired_width(158.),
            );
            ui.checkbox(&mut self.changes_only, "只看变化");
            if ui
                .button("全部新增转待审")
                .on_hover_text("将所有尚未采用的新增行设为待审核，不改动已有编号或已核对的选择")
                .clicked()
            {
                for (row, d) in rows.iter().zip(&mut self.decisions) {
                    if row.change == Change::New && d.choice == Choice::Skip {
                        d.choose(Choice::Draft);
                    }
                }
            }
        });
        let q = self.search.trim().to_lowercase();
        let visible = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                let matches = |c: &Card| {
                    c.code.to_lowercase().contains(&q) || c.title.to_lowercase().contains(&q)
                };
                (!self.changes_only || r.change != Change::Same)
                    && (q.is_empty()
                        || matches(&r.incoming)
                        || r.current
                            .is_some_and(|i| matches(&sheet.materials.cards[i])))
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if let Some(&first) = visible.first() {
            if !visible.contains(&self.index) {
                self.index = first;
            }
            egui::ScrollArea::vertical()
                .id_salt("catalogue-rows")
                .max_height(128.)
                .show(ui, |ui| {
                    for &i in &visible {
                        let r = &rows[i];
                        ui.selectable_value(
                            &mut self.index,
                            i,
                            format!(
                                "{} · {} · {} · {}",
                                label(r.change),
                                r.incoming.code,
                                r.incoming.title,
                                decision(self.decisions[i].choice)
                            ),
                        );
                    }
                });
            ui.push_id(self.index, |ui| {
                review_row(
                    ui,
                    sheet,
                    &rows[self.index],
                    &mut self.decisions[self.index],
                    self.index,
                )
            });
        } else {
            ui.weak("没有符合条件的资料");
        }
        ui.separator();
        let mut selected = 0;
        match self.batch.preview(sheet, &self.decisions) {
            Ok(s) => {
                selected = s.added + s.updated;
                ui.label(format!(
                    "已选择 {selected} 条 · 替换 {} 段 · 追加 {} 段",
                    s.replaced, s.appended
                ));
            }
            Err(e) => {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
        }
        if ui
            .add_enabled(selected > 0, egui::Button::new("检查全部选择"))
            .clicked()
        {
            self.confirm = true;
        }
        if ui.button("取消本次更新").clicked() {
            return Action::Cancel;
        }
        Action::Wait
    }
}

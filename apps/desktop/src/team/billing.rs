use super::{client_for, endpoint};
use chrono::Utc;
use eframe::egui;
use orange_program::{
    team::{Action, Role, Workspace},
    usage::{Detail, Policy, Report},
};
use std::{io::Write, path::Path, sync::mpsc, time::Duration};

fn money(fen: i64) -> String {
    format!("{}.{:02}", fen / 100, fen % 100)
}
fn coverage(s: &str) -> &str {
    match s {
        "unmetered" => "历史未计量",
        "unstarted" => "未启动",
        "live" => "发送中",
        "complete" => "已结算",
        "partial" => "观测不完整",
        _ => s,
    }
}

pub(super) struct Panel {
    month: String,
    room: Option<i64>,
    report: Option<Report>,
    edit: Policy,
    revision: Option<i64>,
    after: Vec<i64>,
    pub details: Option<(i64, Vec<Detail>)>,
    export: Option<mpsc::Receiver<Result<(), String>>>,
    notice: String,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            month: Utc::now().format("%Y-%m").to_string(),
            room: None,
            report: None,
            edit: Policy::default(),
            revision: None,
            after: vec![0],
            details: None,
            export: None,
            notice: String::new(),
        }
    }
}
impl Panel {
    #[cfg(test)]
    pub(super) fn has_report_for(&self, id: i64) -> bool {
        self.report.as_ref().is_some_and(|r| r.room == Some(id))
    }
    fn query(&self, after: i64) -> Action {
        Action::Usage {
            month: self.month.clone(),
            room: self.room,
            after,
        }
    }
    pub(super) fn first_page(&mut self) -> Action {
        self.after = vec![0];
        self.details = None;
        self.query(0)
    }
    pub(super) fn apply(&mut self, data: Report) {
        if self.revision != Some(data.revision) {
            self.edit = data.policy.clone();
            self.revision = Some(data.revision);
        }
        self.report = Some(data);
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        workspace: &Workspace,
        base: &str,
        token: &str,
    ) -> Option<Action> {
        let mut op = None;
        ui.horizontal_wrapped(|ui| {
            ui.label("开播月份（UTC）");
            ui.add(egui::TextEdit::singleline(&mut self.month).desired_width(74.));
            egui::ComboBox::from_id_salt("bill-scope")
                .selected_text(
                    workspace
                        .rooms
                        .iter()
                        .find(|r| Some(r.id) == self.room)
                        .map_or("全部房间", |r| r.title.as_str()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.room, None, "全部房间");
                    for r in &workspace.rooms {
                        ui.selectable_value(&mut self.room, Some(r.id), &r.title);
                    }
                });
            if ui.button("读取用量").clicked() {
                op = Some(self.first_page());
            }
        });
        if let Some(rx) = &self.export {
            match rx.try_recv() {
                Ok(result) => {
                    self.notice = result.map_or_else(|e| e, |_| "CSV 已保存".into());
                    self.export = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.notice = "导出任务已中断".into();
                    self.export = None;
                }
                _ => {}
            }
        }
        if !self.notice.is_empty() {
            ui.label(&self.notice);
        }
        let Some(r) = self
            .report
            .as_ref()
            .filter(|r| r.month == self.month && r.room == self.room)
        else {
            return op;
        };
        ui.label(format!(
            "团队已记录费用 ¥{}，含预留 ¥{}；当前范围费用 ¥{}",
            money(r.spent_fen),
            money(r.committed_fen),
            money(r.scope_fen)
        ));
        ui.label(format!(
            "当前范围合计：节目 {:.2} 分钟，目的地 {:.2} 分钟，模型 {} 次，重试 {} 次",
            r.totals.programme_ms as f64 / 60000.,
            r.totals.output_ms as f64 / 60000.,
            r.totals.model_calls,
            r.totals.retries
        ));
        if r.policy.budget_fen > 0 {
            let ratio = r.committed_fen as f64 / r.policy.budget_fen as f64;
            ui.label(format!(
                "月预算 ¥{}，已用及预留占 {:.1}%",
                money(r.policy.budget_fen),
                ratio * 100.
            ));
            if ratio >= 0.8 {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    if ratio >= 1. {
                        "已达到预算"
                    } else {
                        "已达到预算的 80%"
                    },
                );
            }
        }
        if r.unknown > 0 {
            ui.label(format!(
                "{} 场存在未计量时段，合计仅含已取得的数据",
                r.unknown
            ));
        }
        if workspace.member.role == Role::Admin {
            ui.collapsing("计费单价和预算策略", |ui| {
                for (name, v) in [
                    ("节目（分/小时）", &mut self.edit.programme_fen_hour),
                    ("每个目的地（分/小时）", &mut self.edit.output_fen_hour),
                    ("模型（分/次）", &mut self.edit.model_fen_call),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(name);
                        ui.add(egui::DragValue::new(v).range(0..=1_000_000));
                    });
                }
                ui.horizontal(|ui| {
                    ui.label("每场模型调用额度");
                    ui.add(egui::DragValue::new(&mut self.edit.calls_per_show).range(0..=100_000));
                });
                ui.horizontal(|ui| {
                    ui.label("团队月预算（分，0 为不限）");
                    ui.add(
                        egui::DragValue::new(&mut self.edit.budget_fen)
                            .range(0..=1_000_000_000_000i64),
                    );
                });
                ui.checkbox(
                    &mut self.edit.deny_over_budget,
                    "费用预留超过预算时拒绝新排期",
                );
                if ui
                    .add_enabled(self.edit != r.policy, egui::Button::new("保存用量策略"))
                    .clicked()
                {
                    op = Some(Action::SetUsagePolicy {
                        revision: r.revision,
                        policy: self.edit.clone(),
                    });
                }
            });
        }
        if ui
            .add_enabled(
                self.export.is_none(),
                egui::Button::new("导出整月当前范围 CSV"),
            )
            .clicked()
            && let Some(file) = rfd::FileDialog::new()
                .set_file_name(format!("orange-usage-{}.csv", r.month))
                .save_file()
        {
            let (tx, rx) = mpsc::channel();
            self.export = Some(rx);
            self.notice.clear();
            let (base, token, month, room) =
                (base.to_owned(), token.to_owned(), r.month.clone(), r.room);
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let res = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())
                    .and_then(|rt| rt.block_on(download(&base, &token, &month, room, &file)));
                let _ = tx.send(res);
                ctx.request_repaint();
            });
        }
        for l in &r.lines {
            ui.group(|ui| {
                ui.label(format!(
                    "房间 #{} · 场次 #{} · {} · {}",
                    l.room,
                    l.show,
                    super::calendar::state(&l.state),
                    coverage(&l.coverage)
                ));
                if l.coverage != "unmetered" {
                    if let Some(ms) = l.gpu_engine_ms {
                        ui.label(format!(
                            "媒体进程 GPU 引擎累计 {:.3} 秒，采样覆盖 {:.2} 秒",
                            ms as f64 / 1000.,
                            l.gpu_sample_ms as f64 / 1000.
                        ));
                    } else {
                        ui.label("媒体进程 GPU 读数不可用");
                    }
                    ui.label(format!(
                        "节目 {:.2} 秒，目的地合计 {:.2} 秒，模型 {} 次，¥{}",
                        l.programme_ms as f64 / 1000.,
                        l.output_ms as f64 / 1000.,
                        l.model_calls,
                        money(l.cost_fen)
                    ));
                    if ui.button("按执行代次和目的地核对").clicked() {
                        op = Some(Action::UsageDetail { id: l.show });
                    }
                }
                if let Some((show, runs)) = &self.details
                    && *show == l.show
                {
                    for run in runs {
                        if let Some(s) = &run.sample {
                            ui.label(format!(
                                "第 {} 代 · {} UTC · {}",
                                run.generation,
                                run.seen_utc.as_deref().unwrap_or(""),
                                if s.sealed {
                                    "最终读数"
                                } else {
                                    "最后检查点"
                                }
                            ));
                            for (id, out) in &s.outputs {
                                ui.label(format!(
                                    "{} · {:.2} 秒 · {} 字节 · {} 次重试",
                                    id,
                                    out.frames as f64 * 0.04,
                                    out.bytes,
                                    out.retries
                                ));
                            }
                        } else {
                            ui.label(format!("第 {} 代 · 未取得读数", run.generation));
                        }
                    }
                }
            });
        }
        let next = r.lines.last().map(|l| l.show).filter(|_| r.more);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.after.len() > 1, egui::Button::new("上一页"))
                .clicked()
            {
                self.after.pop();
                op = Some(self.query(*self.after.last().unwrap()));
            }
            if let Some(last) = next
                && ui.button("下一页").clicked()
            {
                self.after.push(last);
                op = Some(self.query(last));
            }
        });
        op
    }
}
pub(super) async fn download(
    base: &str,
    token: &str,
    month: &str,
    room: Option<i64>,
    path: &Path,
) -> Result<(), String> {
    let mut url = endpoint(base).map_err(|e| e.text)?;
    url.set_path("/v1/team/usage.csv");
    let client = client_for(&url, Duration::from_secs(120)).map_err(|e| e.text)?;
    let mut resp = client
        .post(url)
        .bearer_auth(token)
        .json(&serde_json::json!({"month":month,"room":room}))
        .send()
        .await
        .map_err(|_| "连接团队服务失败")?;
    if !resp.status().is_success() {
        return Err(format!("导出失败（HTTP {}）", resp.status()));
    }
    let dir = path.parent().ok_or("缺少输出目录")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    while let Some(bytes) = resp.chunk().await.map_err(|_| "下载中断")? {
        file.write_all(&bytes).map_err(|e| e.to_string())?;
    }
    file.flush().map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

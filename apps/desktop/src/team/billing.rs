mod rooms;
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

pub(super) fn issue(code: Option<&str>) -> &'static str {
    match code {
        Some("malformed") => "格式无效",
        Some("destinations") => "目标与本次线路不符",
        Some("invalid_count") => "计数超出有效范围",
        Some("stale_sequence") => "收到过期序号",
        Some("sequence_conflict") => "同一序号的计数不一致",
        Some("counter_regression") => "累计计数回退",
        Some("after_seal") => "封存后收到变更",
        _ => "未识别的异常",
    }
}

fn generation(ui: &mut egui::Ui, run: &Detail) {
    let node = run
        .node
        .map_or_else(|| "未记录节点".to_owned(), |n| format!("节点 #{n}"));
    ui.strong(format!("第 {} 代 · {node}", run.generation));
    if let Some(start) = &run.began_utc {
        ui.label(format!(
            "执行时间（UTC） {start} 至 {}",
            run.ended_utc.as_deref().unwrap_or("尚未记录结束")
        ));
    }
    match run.rejected {
        Some(n) if n > 0 => {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "已拒绝 {n} 条异常读数，最近一次为{}",
                    issue(run.issue.as_deref())
                ),
            );
        }
        None => {
            ui.weak("此代次未记录读数校验情况");
        }
        Some(_) => {}
    }
    if let Some(s) = &run.sample {
        ui.label(format!(
            "{} UTC · {} #{} · 节目 {:.2} 秒 · 模型 {} 次",
            run.seen_utc.as_deref().unwrap_or(""),
            if s.sealed {
                "最终读数"
            } else {
                "最后检查点"
            },
            s.sequence,
            s.programme_frames as f64 * 0.04,
            s.model_calls
        ));
        if let Some(engine) = s.gpu_engine_ms {
            ui.label(format!(
                "GPU 引擎 {:.3} 秒 · 采样 {:.2} 秒",
                engine as f64 / 1000.,
                s.gpu_sample_ms as f64 / 1000.
            ));
        }
        for (id, out) in &s.outputs {
            ui.label(format!(
                "{id} · {:.2} 秒 · {} 字节 · {} 次重试",
                out.frames as f64 * 0.04,
                out.bytes,
                out.retries
            ));
        }
    } else {
        ui.label("未取得用量读数");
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
    export: Option<mpsc::Receiver<Result<String, String>>>,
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
        let comparison = self
            .report
            .as_ref()
            .filter(|r| r.month == self.month && r.room == self.room)
            .and_then(|r| r.by_room.as_deref())
            .map(|page| page.query)
            .unwrap_or_default();
        self.request(after, comparison)
    }
    fn request(&self, after: i64, comparison: orange_program::usage::RoomQuery) -> Action {
        Action::Usage {
            comparison,
            month: self.month.clone(),
            room: self.room,
            after,
        }
    }
    pub(super) fn first_page(&mut self) -> Action {
        self.after = vec![0];
        self.details = None;
        self.request(0, Default::default())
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
            if ui.add_enabled(self.export.is_none(),egui::Button::new("核对本机 CSV")).clicked()
                && let Some(file)=rfd::FileDialog::new().add_filter("原始用量账单",&["csv"]).pick_file(){
                let (tx,rx)=mpsc::channel();
                self.export=Some(rx);
                self.notice="正在核对本机账单…".into();
                let ctx=ui.ctx().clone();
                std::thread::spawn(move||{
                    let result=std::fs::File::open(file).map_err(|_|"无法打开本机账单".to_owned())
                        .and_then(orange_program::usage::audit::verify).map(|s|if s.shows==0{
                            "CSV 只有表头，无可核对的场次".to_owned()
                        }else{format!(
                            "本机 CSV 内部核对一致 · {} 场 / {} 代 / {} 路明细 · 已记录 {} 分 · 直播中 {} 场，观测不完整 {} 场，历史未计量 {} 场 · 拒绝 {} 条异常读数",
                            s.shows,s.generations,s.outputs,s.cost_fen,s.live,s.partial,s.unmetered,s.rejected_checkpoints
                        )});
                    let _=tx.send(result);
                    ctx.request_repaint();
                });
            }
        });
        if let Some(rx) = &self.export {
            match rx.try_recv() {
                Ok(result) => {
                    self.notice = result.unwrap_or_else(|e| format!("账单处理失败 · {e}"));
                    self.export = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.notice = "账单处理任务已中断".into();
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
        if let Some(page) = r.by_room.as_deref()
            && let Some(choice) = rooms::show(ui, workspace, r.room, page)
        {
            return Some(match choice {
                rooms::Choice::Compare(comparison) => {
                    self.request(*self.after.last().unwrap_or(&0), comparison)
                }
                rooms::Choice::Scope(next) => {
                    self.room = next;
                    self.first_page()
                }
            });
        }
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
        if r.totals.rejected > 0 {
            ui.colored_label(ui.visuals().warn_fg_color,format!("当前范围内已拒绝 {} 条异常用量读数。费用只按已接收的累计读数计算，请展开对应场次核对。",r.totals.rejected));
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
                    .and_then(|rt| rt.block_on(download(&base, &token, &month, room, &file)))
                    .map(|_| "CSV 已保存".to_owned());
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
                if l.rejected > 0 {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("有 {} 条用量读数校验未通过", l.rejected),
                    );
                }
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
                        ui.separator();
                        generation(ui, run);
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
    csv(
        base,
        token,
        "/v1/team/usage.csv",
        serde_json::json!({"month":month,"room":room}),
        path,
        None,
    )
    .await
}
pub(super) async fn csv_response(
    base: &str,
    token: &str,
    route: &str,
    query: serde_json::Value,
    graphics: bool,
) -> Result<reqwest::Response, String> {
    let mut url = endpoint(base).map_err(|e| e.text)?;
    url.set_path(route);
    let client = client_for(&url, Duration::from_secs(120)).map_err(|e| e.text)?;
    let mut request = client.post(url).bearer_auth(token);
    if graphics {
        request = request.header(orange_program::resources::GRAPHICS_HEADER, "1");
    }
    let resp = request
        .json(&query)
        .send()
        .await
        .map_err(|_| "连接团队服务失败")?;
    if !resp.status().is_success() {
        return Err(format!("导出失败（HTTP {}）", resp.status()));
    }
    if !resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(';')
                .next()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("text/csv"))
        })
    {
        return Err("服务未返回 CSV 文件".into());
    }
    Ok(resp)
}

pub(super) async fn csv(
    base: &str,
    token: &str,
    route: &str,
    query: serde_json::Value,
    path: &Path,
    quality_show: Option<i64>,
) -> Result<(), String> {
    let mut resp = csv_response(base, token, route, query, quality_show.is_some()).await?;
    let dir = path.parent().ok_or("缺少输出目录")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    while let Some(bytes) = resp.chunk().await.map_err(|_| "下载中断")? {
        file.write_all(&bytes).map_err(|e| e.to_string())?;
    }
    file.flush().map_err(|e| e.to_string())?;
    if let Some(id) = quality_show {
        let report = orange_program::output_minutes::audit::verify(
            file.reopen().map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        if report.schedule != id {
            return Err("下载的质量记录与所选排期不一致".into());
        }
        file.persist_noclobber(path).map_err(|e| {
            if e.error.kind() == std::io::ErrorKind::AlreadyExists {
                "目标已存在，请改用新文件名".to_string()
            } else {
                e.to_string()
            }
        })?;
    } else {
        file.persist(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generation_warning_shows_node_and_keeps_unavailable_distinct_from_zero() {
        let run:Detail=serde_json::from_value(serde_json::json!({
            "generation":2,"node":13,"began_utc":"2026-01-02 01:02:03","ended_utc":"2026-01-02 01:03:03",
            "rejected":4,"issue":"counter_regression","seen_utc":"2026-01-02 01:03:00",
            "sample":{"sequence":81,"programme_frames":25,"model_calls":2,"sealed":false,
            "outputs":{"one":{"frames":25,"bytes":1500,"retries":1}}}
        })).unwrap();
        let old: Detail = serde_json::from_value(
            serde_json::json!({"generation":1,"sample":null,"seen_utc":null}),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                generation(ui, &old);
                generation(ui, &run);
            });
        });
        let text = output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        for expected in [
            "节点 #13",
            "此代次未记录",
            "4 条异常读数",
            "累计计数回退",
            "最后检查点 #81",
            "1500 字节",
            "1 次重试",
        ] {
            assert!(text.contains(expected), "{expected}");
        }
    }
}

//! The review window and export share the same verified snapshot. Opening
//! a report never changes the selected team room or its live controls.
#[cfg(test)]
mod tests;
use super::{kind_label, outcome};
use eframe::egui;
use orange_program::team::alerts::{
    Kind, PAGE,
    review::{self, BINS, Incident, Report, Scope},
};
use std::{
    fs::File,
    io::{Seek, SeekFrom, Write},
    path::Path,
    sync::mpsc,
    time::Duration,
};
use tempfile::NamedTempFile;

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    pub team: i64,
    pub room: i64,
    pub show: i64,
    pub focus: Option<i64>,
}
impl Target {
    fn matches(self, s: &Scope) -> bool {
        (self.team, self.room, self.show) == (s.team, s.room, s.schedule)
    }
}

struct Snapshot {
    file: NamedTempFile,
    report: Report,
    page: usize,
    rows: Vec<Incident>,
    selected: Option<usize>,
    scroll_to_selection: bool,
}
impl Snapshot {
    fn load(file: NamedTempFile, target: Target) -> Result<Self> {
        let report = review::scan_for(file.reopen().map_err(|e| e.to_string())?, target.focus)?;
        if !target.matches(&report.summary.scope)
            || target.focus.is_some() && report.focus.is_none()
        {
            return Err("告警记录与当前团队、房间或场次不匹配。".into());
        }
        let selected = report.focus;
        let page = selected.unwrap_or(0) / PAGE;
        let mut data = Self {
            file,
            report,
            page,
            rows: vec![],
            selected,
            scroll_to_selection: false,
        };
        if data.report.pages() > 0 {
            data.go(page, selected)?;
        }
        Ok(data)
    }
    fn go(&mut self, page: usize, selected: Option<usize>) -> Result<()> {
        self.rows = self
            .report
            .read_page(self.file.reopen().map_err(|e| e.to_string())?, page)?;
        self.page = page;
        self.selected = selected.or(Some(page * PAGE));
        self.scroll_to_selection = true;
        Ok(())
    }
    async fn download(base: &str, token: &str, target: Target) -> Result<Self> {
        let mut response = crate::team::billing::csv_response(
            base,
            token,
            "/v1/team/alerts.csv",
            serde_json::json!({"show":target.show}),
            false,
        )
        .await?;
        let mut file = NamedTempFile::new().map_err(|e| e.to_string())?;
        while let Some(bytes) = response.chunk().await.map_err(|_| "下载告警记录中断")? {
            file.write_all(&bytes).map_err(|e| e.to_string())?;
        }
        file.flush().map_err(|e| e.to_string())?;
        Self::load(file, target)
    }
}
fn save(mut source: File, path: &Path, expected: Scope) -> Result<()> {
    let dir = path.parent().ok_or("缺少导出目录")?;
    let mut dest = NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    source.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    std::io::copy(&mut source, &mut dest).map_err(|e| e.to_string())?;
    dest.flush()
        .and_then(|_| dest.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    if review::scan(dest.reopen().map_err(|e| e.to_string())?)?
        .summary
        .scope
        != expected
    {
        return Err("告警记录已变化，请重新读取。".into());
    }
    dest.persist_noclobber(path).map_err(|e| {
        if e.error.kind() == std::io::ErrorKind::AlreadyExists {
            "文件已存在，请选择新的文件名。".to_string()
        } else {
            e.to_string()
        }
    })?;
    Ok(())
}

#[derive(Default)]
pub(super) struct Panel {
    target: Option<Target>,
    job: Option<mpsc::Receiver<Result<Snapshot>>>,
    export: Option<mpsc::Receiver<Result<()>>>,
    data: Option<Snapshot>,
    note: String,
}
impl Panel {
    #[cfg(test)]
    pub(super) fn check_copy(&self, path: &Path, id: i64) -> Option<Scope> {
        let snapshot = self.data.as_ref()?;
        let scope = snapshot.report.summary.scope;
        assert_eq!(snapshot.rows[snapshot.selected.unwrap() % PAGE].id, id);
        save(snapshot.file.reopen().unwrap(), path, scope).unwrap();
        let bytes = std::fs::read(path).unwrap();
        assert!(save(snapshot.file.reopen().unwrap(), path, scope).is_err());
        assert_eq!(std::fs::read(path).unwrap(), bytes);
        let report = review::scan(bytes.as_slice()).unwrap();
        assert_eq!(report.summary.scope, scope);
        assert_eq!(report.summary.open, 1);
        assert_eq!(report.summary.unacknowledged, 1);
        Some(scope)
    }
    pub(super) fn select(&mut self, target: Target) {
        *self = Self {
            target: Some(target),
            ..Self::default()
        };
    }
    fn fetch(&mut self, ctx: egui::Context, base: String, token: String, target: Target) {
        self.data = None;
        self.note.clear();
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "无法启动复盘任务".to_string())
                .and_then(|rt| rt.block_on(Snapshot::download(&base, &token, target)));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Ok(Ok(data)) => self.data = Some(data),
                Ok(Err(e)) => self.note = e,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => self.note = "告警复盘任务中断。".into(),
            }
            self.job = None;
        }
        if let Some(rx) = &self.export {
            match rx.try_recv() {
                Ok(Ok(())) => self.note = "已导出并核对当前快照。".into(),
                Ok(Err(e)) => self.note = e,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => self.note = "导出任务中断。".into(),
            }
            self.export = None;
        }
    }
    pub(super) fn show(&mut self, ctx: &egui::Context, base: &str, token: &str) {
        let Some(target) = self.target else {
            return;
        };
        self.poll();
        if self.job.is_none() && self.data.is_none() && self.note.is_empty() {
            self.fetch(ctx.clone(), base.to_owned(), token.to_owned(), target);
        }
        let mut visible = true;
        egui::Window::new("场次告警复盘")
            .id(egui::Id::new(("incident-report", target.team, target.show)))
            .open(&mut visible)
            .default_width(785.)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("房间 #{} · 场次 #{}", target.room, target.show));
                    if ui
                        .add_enabled(
                            self.job.is_none() && self.export.is_none(),
                            egui::Button::new("刷新快照"),
                        )
                        .clicked()
                    {
                        self.fetch(ctx.clone(), base.to_owned(), token.to_owned(), target);
                    }
                    if let Some(data) = &self.data
                        && ui
                            .add_enabled(
                                self.export.is_none(),
                                egui::Button::new("导出本场告警 CSV"),
                            )
                            .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_file_name(format!("orange-alerts-{}.csv", target.show))
                            .save_file()
                    {
                        match data.file.reopen() {
                            Ok(file) => {
                                let scope = data.report.summary.scope;
                                let (tx, rx) = mpsc::channel();
                                let ctx = ctx.clone();
                                self.export = Some(rx);
                                self.note.clear();
                                std::thread::spawn(move || {
                                    let _ = tx.send(save(file, &path, scope));
                                    ctx.request_repaint();
                                });
                            }
                            Err(e) => self.note = e.to_string(),
                        }
                    }
                    if self.job.is_some() || self.export.is_some() {
                        ui.spinner();
                    }
                });
                if !self.note.is_empty() {
                    ui.label(&self.note);
                }
                if let Some(data) = &mut self.data
                    && let Err(e) = review_ui(ui, data)
                {
                    self.note = e;
                }
            });
        if !visible {
            *self = Self::default();
        } else if self.job.is_some() || self.export.is_some() {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
    }
}

fn utc(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|v| v.format("%Y-%m-%d %H:%M:%S%.3f").to_string())
        .unwrap_or_else(|| "时间无效".into())
}
fn span(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}
fn timeline(ui: &mut egui::Ui, data: &Snapshot) -> Option<usize> {
    let scope = data.report.summary.scope;
    ui.label("告警覆盖时间 · 悬停查看区间，点击跳到相关记录");
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(128.), 72.),
        egui::Sense::click(),
    );
    let painter = ui.painter();
    let width = rect.width() / BINS as f32;
    let dim = ui.visuals().faint_bg_color;
    let accent = ui.visuals().warn_fg_color;
    let mark = ui.visuals().selection.stroke.color;
    let chosen = data
        .selected
        .and_then(|n| data.rows.get(n % PAGE))
        .map(|r| scope.incident_bins(r));
    for (i, bin) in data.report.bins.iter().enumerate() {
        let left = rect.left() + i as f32 * width;
        let band = egui::Rect::from_min_size(
            egui::pos2(left, rect.top()),
            egui::vec2((width - 1.).max(1.), rect.height()),
        );
        let (a, b) = (scope.boundary(i), scope.boundary(i + 1));
        painter.rect_filled(band, 1., dim);
        if bin.covered_ms > 0 {
            let h = (band.height() * bin.covered_ms as f32 / (b - a).max(1) as f32).max(3.);
            painter.rect_filled(
                egui::Rect::from_min_max(egui::pos2(left, band.bottom() - h), band.max),
                1.,
                accent,
            );
        }
        if bin.opened > 0 {
            painter.circle_filled(
                egui::pos2(band.center().x, band.top() + 5.),
                2.5,
                ui.visuals().strong_text_color(),
            );
        }
        if chosen.as_ref().is_some_and(|range| range.contains(&i)) {
            painter.line_segment(
                [band.left_bottom(), band.right_bottom()],
                egui::Stroke::new(3.0_f32, mark),
            );
        }
    }
    ui.weak(format!(
        "{} — {} UTC · 圆点表示新增告警，柱高表示区间内有告警的时间占比。",
        utc(scope.starts_ms),
        utc(scope.until_ms)
    ));
    if let Some(pos) = response.hover_pos() {
        let i = (((pos.x - rect.left()) / width) as usize).min(BINS - 1);
        let bin = data.report.bins[i];
        let clicked = response.clicked();
        response.on_hover_text(format!(
            "{} — {} UTC\n新增 {} 条 · 覆盖 {}",
            utc(scope.boundary(i)),
            utc(scope.boundary(i + 1)),
            bin.opened,
            span(bin.covered_ms)
        ));
        if clicked {
            return bin.first;
        }
    }
    None
}
fn details(ui: &mut egui::Ui, e: &Incident) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(format!("告警 #{} · {}", e.id, kind_label(e.kind)));
        ui.label(outcome(e.resolution));
        if e.generation != 0 {
            ui.label(format!("第 {} 代", e.generation));
        }
        if let Some(node) = e.node {
            ui.label(format!("节点 #{node}"));
        }
    });
    ui.label(format!(
        "发现 {} · {} · 持续 {}",
        utc(e.opened_ms),
        e.closed_ms.map(utc).unwrap_or_else(|| "至快照时间".into()),
        span(e.observed_ms)
    ));
    if let (Some(at), Some(by), Some(delay)) = (e.ack_ms, e.member, e.response_ms) {
        ui.label(format!(
            "成员 #{by} 于 {} 确认 · 用时 {}",
            utc(at),
            span(delay)
        ));
    } else {
        ui.label("快照时尚未确认");
    }
    if let Some(q) = e.lane {
        ui.label(format!(
            "目标 #{} · 本代 {} 个质量区间 · 重试 {} 次 · 跳过 {} 帧 · 溢出 {} 包",
            q.slot, q.minutes, q.retries, q.skipped, q.lost_packets
        ));
        ui.weak("统计覆盖本代该目标已记录的分钟，包含本次告警之外的时间。同一目标的多条告警共用这组读数。");
    } else if matches!(e.kind, Kind::Delivery | Kind::NoVideo) {
        ui.weak("没有匹配的目标质量记录，未推算编号或次数。");
    }
}
fn review_ui(ui: &mut egui::Ui, data: &mut Snapshot) -> Result<()> {
    let a = &data.report.summary;
    let s = a.scope;
    ui.weak(format!(
        "团队 #{} · 快照 {} UTC · 共 {} 代 · {} 路目标",
        s.team,
        utc(s.as_of_ms),
        s.attempts,
        s.configured
    ));
    if !s.sampler_fresh() {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "快照时采样尚未更新，记录可能不完整。",
        );
    }
    ui.label(format!(
        "共 {} 条 · 待确认 {} · 仍在发生 {} · 已恢复 {} · 代次更换 {} · 随场结束 {}",
        s.alerts, a.unacknowledged, a.open, a.recovered, a.replaced, a.ended
    ));
    if s.alerts == 0 {
        ui.weak("本场暂无告警记录。未采样的时段和升级前已结束的场次也可能没有记录。");
        return Ok(());
    }
    ui.label(format!(
        "合并重叠后 {} · 最长单次 {} · 最长确认用时 {}",
        span(a.union_ms),
        span(a.longest_ms),
        a.max_response_ms
            .map(span)
            .unwrap_or_else(|| "尚无确认".into())
    ));
    ui.weak("按服务端发现时间统计。仍在发生的告警计至快照时间，告警时长不能用作观众端中断时间或计费时长。");
    if let Some(n) = timeline(ui, data) {
        data.go(n / PAGE, Some(n))?;
    }
    let pages = data.report.pages();
    let change = ui
        .horizontal_wrapped(|ui| {
            if ui
                .add_enabled(data.page > 0, egui::Button::new("上一页告警"))
                .clicked()
            {
                return Some((data.page - 1) * PAGE);
            }
            ui.label(format!("第 {} / {pages} 页", data.page + 1));
            if ui
                .add_enabled(data.page + 1 < pages, egui::Button::new("下一页告警"))
                .clicked()
            {
                return Some((data.page + 1) * PAGE);
            }
            if ui.button("最新告警").clicked() {
                return Some(s.alerts as usize - 1);
            }
            None
        })
        .inner;
    if let Some(n) = change {
        data.go(n / PAGE, Some(n))?;
    }
    let selected = data.selected;
    egui::ScrollArea::vertical()
        .max_height(225.)
        .id_salt(("incidents", s.schedule, data.page))
        .show(ui, |ui| {
            for (i, e) in data.rows.iter().enumerate() {
                let n = data.page * PAGE + i;
                let label = format!(
                    "{}   #{}   {}   {}   {}{}",
                    utc(e.opened_ms),
                    e.id,
                    kind_label(e.kind),
                    outcome(e.resolution),
                    span(e.observed_ms),
                    if e.member.is_none() {
                        " · 待确认"
                    } else {
                        ""
                    }
                );
                let item = ui.selectable_label(selected == Some(n), label);
                if selected == Some(n) && data.scroll_to_selection {
                    item.scroll_to_me(Some(egui::Align::Center));
                    data.scroll_to_selection = false;
                }
                if item.clicked() {
                    data.selected = Some(n);
                }
            }
        });
    if let Some(row) = data.selected.and_then(|n| data.rows.get(n % PAGE)) {
        ui.separator();
        details(ui, row);
    }
    Ok(())
}

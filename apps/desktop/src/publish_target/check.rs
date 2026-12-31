//! Optional connection rehearsal for the local destination editors.
//! The task owns only an authority and its trust policy. It cannot publish.
use super::{TrustAnchor, egui, server_url};
use orange_rtmp::check::{Endpoint, Report, Step};
use std::{
    collections::BTreeMap,
    sync::mpsc,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

const REVIEW: Duration = Duration::from_secs(30);
const KEEP: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(crate) struct Desk {
    revision: u64,
    rows: BTreeMap<usize, Row>,
}
struct Row {
    address: egui::Id,
    endpoint: Endpoint,
    state: State,
}
enum State {
    Review(Instant),
    Running {
        // Dropping this sender on an edit or cancellation wakes the task
        // even if no network bytes arrive. Its response channel is private.
        _cancel: oneshot::Sender<()>,
        result: mpsc::Receiver<(Instant, Option<Report>)>,
    },
    Done(Instant, Option<Report>),
}

fn start(ctx: &egui::Context, endpoint: Endpoint) -> State {
    let ctx = ctx.clone();
    let (stop, cancelled) = oneshot::channel();
    let (tx, result) = mpsc::channel();
    let work = std::thread::Builder::new()
        .name("publish-check".into())
        .spawn(move || {
            let report = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()
                .and_then(|runtime| {
                    let answer = runtime.block_on(async {
                        tokio::select! {
                            biased;
                            _ = cancelled => None,
                            report = endpoint.check() => Some(report),
                        }
                    });
                    // The system resolver can outlive cancellation. Do not wait for
                    // it on shutdown or allow a late resolution to open a socket.
                    runtime.shutdown_background();
                    answer
                });
            if tx.send((Instant::now(), report)).is_ok() {
                ctx.request_repaint();
            }
        });
    if work.is_err() {
        return State::Done(Instant::now(), None);
    }
    State::Running {
        _cancel: stop,
        result,
    }
}

impl State {
    fn refresh(&mut self, now: Instant) -> bool {
        if let Self::Running { result, .. } = self {
            match result.try_recv() {
                Ok((when, report)) => *self = Self::Done(when, report),
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => *self = Self::Done(now, None),
            }
        }
        match self {
            Self::Review(at) => now.saturating_duration_since(*at) < REVIEW,
            Self::Done(at, _) => now.saturating_duration_since(*at) < KEEP,
            Self::Running { .. } => true,
        }
    }
}

impl Desk {
    pub(crate) fn reset(&mut self) {
        self.rows.clear();
    }

    pub(crate) fn begin(&mut self, revision: u64, len: usize) {
        if self.revision != revision {
            self.reset();
            self.revision = revision;
        }
        self.rows.retain(|n, _| *n <= len);
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        number: usize,
        server: &str,
        editing_link: bool,
        trust: Option<&TrustAnchor>,
    ) {
        let Some(endpoint) = (!editing_link)
            .then(|| server_url(server.trim(), "check").ok())
            .flatten()
            .and_then(|url| Endpoint::from_server(url, trust))
        else {
            self.rows.remove(&number);
            return;
        };
        let address = egui::Id::new(server.trim());
        let now = Instant::now();
        if self.rows.get_mut(&number).is_some_and(|row| {
            row.address != address || row.endpoint != endpoint || !row.state.refresh(now)
        }) {
            self.rows.remove(&number);
        }
        let busy = self
            .rows
            .iter()
            .any(|(n, row)| *n != number && !matches!(row.state, State::Done(..)));
        let state = self.rows.get(&number).map(|row| &row.state);
        let mut next = None;
        let mut clear = false;
        match state {
            Some(State::Review(at)) => {
                ui.ctx()
                    .request_repaint_after(REVIEW.saturating_sub(at.elapsed()));
                ui.label(format!("目标 {number} · {}", endpoint.label()));
                if endpoint.secure() {
                    ui.weak(if trust.is_some() {
                        "使用本目标的专用 CA"
                    } else {
                        "使用系统信任"
                    });
                }
                ui.weak("将连接此服务器并完成握手，不发送应用路径、推流码或音视频。服务端可记录本次连接。");
                ui.horizontal_wrapped(|ui| {
                    clear = ui.button("取消测试").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape));
                    if ui.button("确认仅测试握手").clicked() && !clear && at.elapsed() < REVIEW
                    {
                        next = Some(start(ui.ctx(), endpoint.clone()));
                    }
                });
            }
            Some(State::Running { .. }) => {
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label(format!("正在测试目标 {number} · {}", endpoint.label()));
                    clear = ui.button("取消测试").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape));
                });
            }
            done => {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(!busy, egui::Button::new(format!("测试目标 {number} 连接…")))
                        .on_disabled_hover_text("请先完成或取消另一路测试")
                        .on_hover_text("只检查服务器握手，可不填推流码。不会开播。")
                        .clicked()
                    {
                        next = Some(State::Review(now));
                    }
                    if let Some(State::Done(at, report)) = done {
                        ui.ctx().request_repaint_after(Duration::from_secs(1));
                        ui.weak(format!(
                            "{} 秒前 · {}",
                            at.elapsed().as_secs(),
                            endpoint.label()
                        ));
                        clear = ui.small_button("清除结果").clicked();
                        ui.end_row();
                        if let Some(report) = report {
                            display(ui, report);
                        } else {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                "无法运行连接测试，请重试。",
                            );
                        }
                    }
                });
            }
        }
        if clear {
            self.rows.remove(&number);
        } else if let Some(state) = next {
            self.rows.insert(
                number,
                Row {
                    address,
                    endpoint,
                    state,
                },
            );
        }
    }
}

fn display(ui: &mut egui::Ui, report: &Report) {
    if let Some(step) = report.failed {
        let (stage, help) = match step {
            Step::Connection => ("服务器连接", "检查主机名、端口和网络"),
            Step::Tls => ("TLS 握手", "检查证书、主机名及信任设置"),
            Step::Rtmp => ("RTMP 握手", "核对推流协议和接入端口"),
        };
        let issue = if report.timed_out { "超时" } else { "失败" };
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("{stage}{issue}，请{help}。"),
        );
    } else {
        ui.label("握手成功 · 未验证推流码、开播权限或观看端");
    }
    if let Some(network) = report.network {
        ui.weak(network.summary());
    }
    let mut parts = Vec::new();
    for (label, ms) in [
        ("连接", report.connect_ms),
        ("TLS", report.tls_ms),
        ("RTMP", report.rtmp_ms),
        ("总计", Some(report.total_ms)),
    ] {
        if let Some(ms) = ms {
            parts.push(format!("{label} {ms} ms"));
        }
    }
    ui.weak(parts.join(" · "))
        .on_hover_text("连接包含域名解析和 TCP。各阶段仅显示成功耗时，总计包含失败等待。");
}

#[cfg(test)]
impl Desk {
    pub(crate) fn last(&self, n: usize) -> Option<Report> {
        match &self.rows.get(&n)?.state {
            State::Done(_, report) => *report,
            _ => None,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn route_test_expiry_is_measured_from_completion() {
        let when = Instant::now();
        let mut state = State::Review(when);
        assert!(state.refresh(when + REVIEW - Duration::from_millis(1)));
        assert!(!state.refresh(when + REVIEW));
        let (tx, result) = mpsc::channel();
        let (stop, _) = oneshot::channel();
        let mut waiting = State::Running {
            _cancel: stop,
            result,
        };
        tx.send((when, Some(Report::default()))).unwrap();
        assert!(!waiting.refresh(when + KEEP));
    }
}

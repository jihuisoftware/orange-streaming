//! A read-only channel snapshot is independent of the local send indicator,
//! manual viewing observations and moderation queue.
mod watch;
use eframe::egui;
use orange_youtube::broadcast::State;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};
const COOLDOWN: Duration = Duration::from_secs(30);
const FRESH: Duration = Duration::from_secs(60);
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Report {
    Broadcast(State),
    Unavailable,
    WrongChannel,
    Authorization,
    Limited(u64),
}

impl Report {
    fn label(self) -> &'static str {
        match self {
            Self::Broadcast(State::Live) => "平台显示直播中",
            Self::Broadcast(State::Upcoming) => "平台显示待开播",
            Self::Broadcast(State::Ended) => "平台显示已结束",
            Self::Broadcast(State::Inactive) => "平台未显示直播",
            Self::Unavailable => "暂时无法核对平台状态",
            Self::WrongChannel => "返回的频道或视频不匹配，请核对授权",
            Self::Authorization => "平台未接受授权，请核对或重新连接",
            Self::Limited(_) => "平台查询受限，请稍后再试",
        }
    }
}

type Reply = oneshot::Sender<(Instant, Report)>;
pub(super) struct Queries(mpsc::Receiver<Reply>);

impl Queries {
    // Runs in the existing OAuth task, concurrently with chat and refresh.
    // Tokens never pass through either UI channel.
    pub(super) async fn serve<F: Future<Output = Report>>(
        mut self,
        ctx: &egui::Context,
        lookup: impl Fn() -> F,
    ) {
        while let Some(mut reply) = self.0.recv().await {
            let result = tokio::select! {
                biased;
                _=reply.closed()=>continue,
                result=tokio::time::timeout(TIMEOUT,lookup())=>result.unwrap_or(Report::Unavailable),
            };
            let _ = reply.send((Instant::now(), result));
            ctx.request_repaint();
        }
    }
}

pub(super) struct Check {
    watch: watch::Watch,
    request: mpsc::Sender<Reply>,
    pending: Option<oneshot::Receiver<(Instant, Report)>>,
    link: Option<i64>,
    last: Option<(Instant, Report)>,
    next: Option<Instant>,
}
pub(super) fn channel() -> (Check, Queries) {
    let (request, rx) = mpsc::channel(1);
    (
        Check {
            watch: Default::default(),
            request,
            pending: None,
            link: None,
            last: None,
            next: None,
        },
        Queries(rx),
    )
}

impl Check {
    fn wait(&self) -> u64 {
        self.next
            .map(|time| {
                time.saturating_duration_since(Instant::now())
                    .as_millis()
                    .div_ceil(1000) as u64
            })
            .unwrap_or_default()
    }
    pub(super) fn ask(&mut self, link: i64) -> bool {
        self.ask_at(link, Instant::now())
    }
    fn ask_at(&mut self, link: i64, now: Instant) -> bool {
        if self.pending.is_some() || self.next.is_some_and(|at| at > now) {
            return false;
        }
        let (reply, rx) = oneshot::channel();
        if self.request.try_send(reply).is_err() {
            return false;
        }
        self.link = Some(link);
        self.next = Some(now + COOLDOWN);
        self.pending = Some(rx);
        self.last = None;
        true
    }
    pub(super) fn tick(&mut self, link: Option<i64>) {
        self.tick_at(link, Instant::now());
    }
    fn rate_limit(&mut self, at: Instant, seconds: u64) {
        let until = at + Duration::from_secs(seconds.clamp(30, 365 * 86400));
        self.next = Some(self.next.map_or(until, |v| v.max(until)));
    }
    fn discard_pending(&mut self) {
        // Do not throw away an already delivered Retry-After when the
        // operator stops watching or the output connection changes.
        if let Some(mut pending) = self.pending.take()
            && let Ok((at, Report::Limited(seconds))) = pending.try_recv()
        {
            self.rate_limit(at, seconds);
        }
    }
    fn tick_at(&mut self, link: Option<i64>, now: Instant) {
        if self.link != link {
            self.watch.disconnected();
            self.discard_pending();
            self.last = None;
            self.link = link;
        }
        if let Some(pending) = &mut self.pending {
            let (at, value) = match pending.try_recv() {
                Ok(answer) => answer,
                Err(oneshot::error::TryRecvError::Empty) => return,
                Err(oneshot::error::TryRecvError::Closed) => (now, Report::Unavailable),
            };
            self.pending = None;
            if let Report::Limited(seconds) = value {
                self.rate_limit(at, seconds);
            }
            self.last = Some((at, value));
            self.watch.observed(at, value);
        }
        if let Some(link) = link
            && self.watch.due(now)
            && self.next.is_none_or(|at| now >= at)
            && !self.ask_at(link, now)
        {
            self.watch.observed(now, Report::Unavailable);
        }
    }
    pub(super) fn current(&self) -> Option<Report> {
        self.last
            .filter(|(at, _)| at.elapsed() < FRESH)
            .map(|(_, report)| report)
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, link: Option<i64>) {
        self.tick(link);
        ui.horizontal_wrapped(|ui| {
            let wait = self.wait();
            let title = if self.pending.is_some() {
                "正在查询平台…".to_owned()
            } else if wait > 0 {
                format!("查询开播状态（{wait} 秒后可用）")
            } else {
                "查询开播状态".to_owned()
            };
            if ui
                .add_enabled(
                    link.is_some() && wait == 0 && self.pending.is_none(),
                    egui::Button::new(title),
                )
                .clicked()
                && let Some(link) = link
            {
                self.ask(link);
            }
            if let Some((at, _)) = self.last {
                if let Some(result) = self.current() {
                    ui.label(format!(
                        "{} · {} 秒前",
                        result.label(),
                        at.elapsed().as_secs()
                    ));
                } else {
                    ui.weak("查询结果已过期");
                }
            }
        });
        ui.weak(
            "只查询上方视频或频道。平台开播状态无法确认本机推流对应关系，音画仍需在播放器核验。",
        );
        self.watch_controls(ui, link);
        if self.watching() || self.wait() > 0 || self.current().is_some() {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discard_late_or_stale_results_and_keep_rate_limits_across_reconnects() {
        let (mut check, mut queries) = channel();
        assert!(check.ask(5));
        let pending = queries.0.try_recv().unwrap();
        assert!(!check.ask(5));
        check.tick(Some(6));
        assert!(
            pending
                .send((Instant::now(), Report::Broadcast(State::Live)))
                .is_err()
        );
        assert!(check.current().is_none() && !check.ask(6));
        check.next = None;
        assert!(check.ask(6));
        queries
            .0
            .try_recv()
            .unwrap()
            .send((Instant::now() - FRESH, Report::Broadcast(State::Live)))
            .unwrap();
        check.tick(Some(6));
        assert!(check.current().is_none());
        check.next = None;
        assert!(check.ask(6));
        queries
            .0
            .try_recv()
            .unwrap()
            .send((Instant::now(), Report::Limited(120)))
            .unwrap();
        check.tick(Some(6));
        assert_eq!(check.current(), Some(Report::Limited(120)));
        check.tick(None);
        assert!(check.current().is_none() && check.wait() > 115 && !check.ask(7));
    }
}

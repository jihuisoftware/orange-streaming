//! Only this background thread talks to the chat service. Dropping the
//! receiver cancels a pending page or backoff without blocking playout.
use super::status::{self, Report};
use eframe::egui;
use orange_youtube::{Google, Keys, Lease, Page};
use std::time::Duration;
use tokio::sync::{mpsc, watch};

pub(super) enum Update {
    Page(Page),
    Twitch(super::twitch::Notice),
    Retry(&'static str, u64, bool),
    Stop(&'static str),
}
pub(super) struct Feed {
    updates: mpsc::Receiver<Update>,
    pub(super) check: status::Check,
}
impl Feed {
    #[cfg(test)]
    pub(super) fn blocking_recv(&mut self) -> Option<Update> {
        self.updates.blocking_recv()
    }
    pub(super) fn new(updates: mpsc::Receiver<Update>) -> (Self, status::Queries) {
        let (check, queries) = status::channel();
        (Self { updates, check }, queries)
    }
    pub(super) fn try_recv(&mut self) -> Result<Update, mpsc::error::TryRecvError> {
        self.updates.try_recv()
    }
}
pub(super) fn explanation(code: &str) -> &'static str {
    match code {
        "rate_limited" => "评论请求受到限流",
        "api_quota" => "评论接口配额不足，恢复后请重新连接",
        "token_expired" => "正在更新授权",
        "authorization_required" => "授权已失效，请重新授权后连接",
        "not_owned_video" | "channel_changed" => "视频不属于当前授权频道",
        "chat_ended" => "该场聊天已结束",
        "chat_unavailable" => "无法读取该视频的聊天",
        "video_not_found" => "未找到视频，请核对视频编号",
        "awaiting_live_chat" => "正在等待聊天室开放",
        "cursor_lost" => "分页位置失效，可能遗漏部分评论",
        "network_error" | "provider_unavailable" => "暂时无法连接评论服务",
        _ => "评论服务返回异常，请检查授权和直播状态",
    }
}
async fn pages(
    mut google: Google,
    video: &str,
    tx: &mpsc::Sender<Update>,
    ctx: &egui::Context,
    reader: watch::Sender<Option<orange_youtube::broadcast::Reader>>,
) {
    let mut cursor = Lease::default();
    loop {
        let page = google.page(video, &cursor).await;
        reader.send_replace(google.broadcast_reader());
        let (update, delay, stop) = match page {
            Ok(page) => {
                cursor.chat = Some(page.chat.clone());
                cursor.channel = Some(page.channel.clone());
                cursor.page = page.next.clone();
                cursor.failures = 0;
                let delay = page.wait_ms;
                let ended = page.ended;
                (Update::Page(page), delay, ended)
            }
            Err(e) if e.state == "retry" => {
                if e.reset {
                    cursor.page = None;
                }
                cursor.failures = (cursor.failures + 1).min(20);
                (
                    Update::Retry(e.reason, e.wait_ms.max(1000) as u64, e.reset),
                    e.wait_ms,
                    false,
                )
            }
            Err(e) => (Update::Stop(explanation(e.reason)), 0, true),
        };
        if tx.send(update).await.is_err() {
            return;
        }
        ctx.request_repaint();
        if stop {
            return;
        }
        tokio::time::sleep(Duration::from_millis(delay.max(1000) as u64)).await;
    }
}
pub(super) fn start(
    video: String,
    ctx: egui::Context,
    connect: impl FnOnce() -> Result<Google, orange_youtube::Error> + Send + 'static,
) -> Result<Feed, &'static str> {
    if !orange_youtube::valid_video(&video) {
        return Err("请填写 11 位 YouTube 视频编号");
    }
    let (tx, rx) = mpsc::channel(2);
    let (feed, queries) = Feed::new(rx);
    std::thread::Builder::new()
        .name("studio-comments".into())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async {
                let Ok(google) = connect() else {
                    let _ = tx
                        .send(Update::Stop("无法读取授权，请检查授权文件和当前系统用户"))
                        .await;
                    ctx.request_repaint();
                    return;
                };
                let (reader, current) = watch::channel(None::<orange_youtube::broadcast::Reader>);
                let lookup = || {
                    let reader = current.borrow().clone();
                    let video = video.as_str();
                    async move {
                        let Some(reader) = reader else {
                            return Report::Authorization;
                        };
                        match reader.lookup(video).await {
                            Ok(state) => Report::Broadcast(state),
                            Err(e) => match e.reason {
                                "not_owned_video" => Report::WrongChannel,
                                "authorization_required" | "token_expired" => Report::Authorization,
                                "rate_limited" | "api_quota" => {
                                    Report::Limited((e.wait_ms.max(0) as u64).div_ceil(1000))
                                }
                                _ => Report::Unavailable,
                            },
                        }
                    }
                };
                tokio::select! {
                    biased;
                    _=tx.closed()=>{},
                    _=pages(google,&video,&tx,&ctx,reader)=>{},
                    _=queries.serve(&ctx,lookup)=>{}
                }
            });
        })
        .map_err(|_| "无法启动评论采集线程")?;
    Ok(feed)
}
pub(super) fn connect(video: String, ctx: egui::Context) -> Result<Feed, &'static str> {
    #[cfg(windows)]
    {
        let path = rfd::FileDialog::new()
            .set_title("选择当前 Windows 用户的 YouTube 只读授权文件")
            .pick_file()
            .ok_or("已取消授权文件选择")?;
        start(video, ctx, move || {
            let keys: Keys = orange_youtube::load(&path)?;
            Google::new(keys)
        })
    }
    #[cfg(not(windows))]
    {
        start(video, ctx, || Google::new(Keys::env()?))
    }
}

//! One bounded page request at a time. A single authenticated connection
//! pool serves all the thumbnails on a page. Never queue missed refreshes.
use super::{Key, Scope};
use crate::team::{Failure, call_with, client_for, endpoint};
use eframe::egui;
use orange_program::team::{
    Action, LiveCue, PREVIEW_FRESH_MS, Reply,
    multiview::{Cursor, Page},
};
use std::{
    collections::BTreeMap,
    sync::mpsc,
    time::{Duration, Instant},
};

pub(super) struct Fetch {
    pub after: i64,
    pub cursors: Vec<Cursor>,
    pub began: Instant,
}
pub(super) struct Reading {
    pub page: Page,
    pub images: BTreeMap<Key, egui::ColorImage>,
    pub began: Instant,
}
impl Reading {
    pub fn decode(mut page: Page, scope: Scope, fetch: &Fetch) -> Result<Self, Failure> {
        if (page.team, page.member, page.role) != (scope.team, scope.member, scope.role) {
            return Err(Failure {
                status: Some(reqwest::StatusCode::UNAUTHORIZED),
                text: "成员权限已变化".into(),
            });
        }
        if !page.valid_for(scope.team, scope.member, fetch.after) {
            return Err(Failure::message("团队监看数据无效"));
        }
        let mut images = BTreeMap::new();
        for item in &mut page.items {
            for p in &mut item.previews {
                if let Some(bytes) = p.jpeg.take()
                    && let Some(age) = p.age_ms
                    && fetch.began.elapsed() < Duration::from_millis(PREVIEW_FRESH_MS - age as u64)
                    && let Some(image) = crate::viewing::thumbnail(&bytes, p.canvas)
                {
                    images.insert((p.show, p.generation, p.canvas), image);
                }
            }
        }
        Ok(Self {
            page,
            images,
            began: fetch.began,
        })
    }
}

pub(super) struct Worker {
    pub send: mpsc::SyncSender<Fetch>,
    pub recv: mpsc::Receiver<Result<Reading, Failure>>,
}
impl Worker {
    pub fn start(
        base: &str,
        token: &str,
        scope: Scope,
        ctx: egui::Context,
    ) -> Result<Self, Failure> {
        let url = endpoint(base)?;
        let client = client_for(&url, Duration::from_secs(3))?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| Failure::message("无法启动团队监看"))?;
        let key = token.to_owned();
        let (send, requests) = mpsc::sync_channel::<Fetch>(1);
        let (tx, recv) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            for mut fetch in requests {
                let op = Action::Multiview {
                    after: fetch.after,
                    cursors: std::mem::take(&mut fetch.cursors),
                };
                let reply = rt
                    .block_on(call_with(&client, &url, &key, op))
                    .and_then(|r| {
                        let Reply::Multiview(page) = r else {
                            return Err(Failure::message("请使用支持团队监看的服务版本"));
                        };
                        Reading::decode(page, scope, &fetch)
                    });
                let denied = reply
                    .as_ref()
                    .is_err_and(|e| e.status == Some(reqwest::StatusCode::UNAUTHORIZED));
                if tx.send(reply).is_err() {
                    break;
                }
                ctx.request_repaint();
                if denied {
                    break;
                }
            }
        });
        Ok(Self { send, recv })
    }
}

// Control requests use a separate lane. The HTTP response only confirms
// queuing. The next generation-bound page must confirm the applied revision.
pub(super) fn switch(
    base: &str,
    token: &str,
    ctx: egui::Context,
    show: i64,
    generation: i32,
    cue: LiveCue,
) -> Result<mpsc::Receiver<Result<(), Failure>>, Failure> {
    let url = endpoint(base)?;
    let token = token.to_owned();
    let request_id = crate::production::nonce().map_err(Failure::message)?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = (|| {
            let client = client_for(&url, Duration::from_secs(4))?;
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| Failure::message("无法启动场景控制"))?;
            let response = rt.block_on(call_with(
                &client,
                &url,
                &token,
                Action::LiveCue {
                    id: show,
                    generation,
                    request_id,
                    cue,
                },
            ))?;
            match response {
                Reply::CueQueued(c) if c.show == show && c.generation == generation => Ok(()),
                _ => Err(Failure::message("切换响应与当前场次不匹配")),
            }
        })();
        let _ = tx.send(result);
        ctx.request_repaint();
    });
    Ok(rx)
}

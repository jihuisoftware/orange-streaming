//! Bounded retries and controls shared by team scene uploads and downloads.
//! The UI observes byte counts only. No partial file is published.
use super::{Failure, StatusCode, client_for, error};
use eframe::egui;
use orange_program::team::{SceneReceipt, UPLOAD_ID, UPLOAD_OPERATION, UPLOAD_SIZE};
use reqwest::{Client, RequestBuilder, Url};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::watch;

#[cfg(test)]
mod exercise;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(super) use exercise::verify_pause;

#[derive(Clone, Copy, Default)]
pub(super) struct View {
    pub phase: &'static str,
    pub done: u64,
    pub total: u64,
    pub retries: u32,
    pub restarts: u32,
    pub resumable: bool,
    pub held: bool,
}

pub(super) struct Progress {
    pub view: Mutex<View>,
    paused: watch::Sender<bool>,
    cleanup: Mutex<Option<Arc<Ticket>>>,
}
impl Default for Progress {
    fn default() -> Self {
        Self {
            view: Default::default(),
            paused: watch::channel(false).0,
            cleanup: Default::default(),
        }
    }
}
impl Progress {
    pub fn update(&self, phase: &'static str, done: u64, total: u64, resumable: bool) {
        let mut v = self.view.lock().unwrap();
        if done < v.done {
            v.restarts += 1;
        }
        v.done = done;
        v.total = total;
        v.phase = phase;
        v.resumable = resumable;
    }
    pub fn show(&self, ui: &mut egui::Ui) {
        let v = *self.view.lock().unwrap();
        if v.total == 0 {
            ui.label("正在校验场景包…");
            return;
        }
        let paused = *self.paused.borrow();
        let label = if v.held {
            "已暂停"
        } else if paused && v.resumable {
            "已请求暂停"
        } else {
            v.phase
        };
        ui.add(
            egui::ProgressBar::new(v.done as f32 / v.total as f32).text(format!(
                "{} · {:.2} / {:.2} MiB",
                label,
                v.done as f64 / 1048576.,
                v.total as f64 / 1048576.
            )),
        );
        if v.resumable
            && ui
                .small_button(if paused {
                    "继续传输"
                } else {
                    "暂停传输"
                })
                .clicked()
        {
            self.paused.send_replace(!paused);
        }
        if v.retries > 0 {
            ui.label(format!("重试 {} 次", v.retries));
        }
        if v.restarts > 0 {
            ui.label("服务端未保留进度，已从头传输。");
        }
        ui.ctx().request_repaint_after(Duration::from_millis(150));
    }
    pub fn watch(&self) -> watch::Receiver<bool> {
        self.paused.subscribe()
    }
    pub async fn resume(&self) {
        if *self.paused.borrow() {
            self.view.lock().unwrap().held = true;
            let _ = self.watch().wait_for(|p| !*p).await;
            self.view.lock().unwrap().held = false;
        }
    }
    pub async fn retry(&self, why: Failure) -> Result<(), Failure> {
        let count = {
            let mut v = self.view.lock().unwrap();
            if v.retries >= 4 {
                return Err(why);
            }
            v.retries += 1;
            v.phase = "网络中断或服务繁忙，等待重试";
            v.retries
        };
        tokio::time::sleep(Duration::from_millis(250 << (count - 1))).await;
        Ok(())
    }
    pub async fn finish(&self, cleanup: bool) {
        let ticket = self.cleanup.lock().unwrap().take();
        if cleanup && let Some(ticket) = ticket {
            let _ = ticket
                .request("discard")
                .timeout(Duration::from_secs(3))
                .send()
                .await;
        }
    }
}

pub(super) fn transient(code: StatusCode) -> bool {
    matches!(code.as_u16(), 408 | 429 | 500 | 502 | 503 | 504)
}

pub(super) struct Ticket {
    client: Client,
    endpoint: Url,
    key: String,
    id: String,
    total: u64,
}

impl Ticket {
    pub fn create(
        url: &Url,
        key: &str,
        total: u64,
        progress: &Progress,
    ) -> Result<Arc<Self>, Failure> {
        let mut endpoint = url.clone();
        endpoint.set_path(&format!("{}/transfer", url.path()));
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| Failure::message("无法初始化场景任务"))?;
        let ticket = Arc::new(Self {
            client: client_for(url, Duration::from_secs(125))?,
            endpoint,
            key: key.to_owned(),
            id: format!("{:032x}", u128::from_be_bytes(bytes)),
            total,
        });
        *progress.cleanup.lock().unwrap() = Some(ticket.clone());
        Ok(ticket)
    }
    pub fn request(&self, op: &str) -> RequestBuilder {
        self.client
            .post(self.endpoint.clone())
            .bearer_auth(&self.key)
            .header(UPLOAD_OPERATION, op)
            .header(UPLOAD_ID, &self.id)
            .header(UPLOAD_SIZE, self.total)
    }

    pub async fn send(&self, request: RequestBuilder) -> Result<SceneReceipt, Failure> {
        let interrupted = || Failure::message("场景上传中断，请重新选择原场景包");
        let mut reply = request.send().await.map_err(|_| interrupted())?;
        if reply.status() != StatusCode::OK {
            return Err(error(reply.status()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = reply.chunk().await.map_err(|_| interrupted())? {
            if body.len() + chunk.len() > 65536 {
                return Err(invalid());
            }
            body.extend_from_slice(&chunk);
        }
        let receipt: SceneReceipt = serde_json::from_slice(&body).map_err(|_| invalid())?;
        if receipt.id != self.id || receipt.total != self.total || receipt.offset > self.total {
            return Err(invalid());
        }
        Ok(receipt)
    }
}

pub(super) fn invalid() -> Failure {
    Failure {
        status: Some(StatusCode::UNPROCESSABLE_ENTITY),
        text: "场景传输回执与本次任务不符，已停止".into(),
    }
}

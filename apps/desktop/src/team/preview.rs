use super::{Failure, call_with, client_for, endpoint};
use eframe::egui;
use orange_program::{
    canvas::Canvas,
    team::{Action, PREVIEW_FRESH_MS, Preview, Reply, Show},
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    show: i64,
    generation: i32,
    canvas: Canvas,
}
struct Request {
    target: Target,
    after: Option<i64>,
    began: Instant,
}
struct Received {
    reply: Preview,
    image: Option<egui::ColorImage>,
}
struct Worker {
    send: mpsc::SyncSender<Request>,
    recv: mpsc::Receiver<(Request, Result<Received, Failure>)>,
}
impl Worker {
    fn start(base: &str, key: &str, ctx: egui::Context) -> Result<Self, Failure> {
        let url = endpoint(base)?;
        let client = client_for(&url, Duration::from_secs(3))?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| Failure::message("预览任务无法启动"))?;
        let key = key.to_owned();
        let (send, requests) = mpsc::sync_channel::<Request>(1);
        let (responses, recv) = mpsc::channel();
        std::thread::spawn(move || {
            for request in requests {
                let t = request.target;
                let result = rt.block_on(async {
                    let Reply::Preview(mut reply) = call_with(
                        &client,
                        &url,
                        &key,
                        Action::Preview {
                            id: t.show,
                            generation: t.generation,
                            canvas: t.canvas,
                            after: request.after,
                        },
                    )
                    .await?
                    else {
                        return Err(Failure::message("无法识别节目预览响应"));
                    };
                    if (reply.show, reply.generation, reply.canvas)
                        != (t.show, t.generation, t.canvas)
                    {
                        return Err(Failure::message("节目预览场次或执行代次已变化"));
                    }
                    let image = reply
                        .jpeg
                        .take()
                        .as_deref()
                        .map(|v| {
                            crate::viewing::thumbnail(v, t.canvas)
                                .ok_or_else(|| Failure::message("节目预览图像无效"))
                        })
                        .transpose()?;
                    Ok(Received { reply, image })
                });
                if responses.send((request, result)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Ok(Self { send, recv })
    }
}
struct Picture {
    sample: i64,
    expires: Instant,
    texture: egui::TextureHandle,
}
#[derive(Default)]
pub(super) struct Panel {
    selected: Option<Target>,
    worker: Option<Worker>,
    pending: bool,
    next: Option<Instant>,
    picture: Option<Picture>,
    status: String,
}
impl Panel {
    fn select(&mut self, target: Target) {
        if self.selected != Some(target) {
            self.selected = Some(target);
            self.picture = None;
            self.next = None;
            self.status.clear();
        }
    }
    pub fn reconcile(&mut self, shows: &[Show]) {
        let Some(selected) = self.selected else {
            return;
        };
        let Some(show) = shows.iter().find(|s| s.id == selected.show) else {
            *self = Self::default();
            return;
        };
        if !matches!(
            show.state.as_str(),
            "sending" | "queued" | "starting" | "unreachable"
        ) {
            *self = Self::default();
            return;
        }
        self.select(Target {
            generation: show.attempts,
            ..selected
        });
        if show.state != "sending" {
            self.picture = None;
        }
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        show: &Show,
        canvases: &[Canvas],
        base: &str,
        token: &str,
    ) {
        let Some(&first) = canvases.first() else {
            return;
        };
        if self.selected.is_none_or(|t| t.show != show.id) {
            if !ui.button("查看节目预览").clicked() {
                return;
            }
            self.select(Target {
                show: show.id,
                generation: show.attempts,
                canvas: first,
            });
        }
        let mut canvas = self.selected.unwrap().canvas;
        if !canvases.contains(&canvas) {
            canvas = first;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("节点节目预览 · 第 {} 代 · 静音", show.attempts));
            for &c in canvases {
                ui.selectable_value(&mut canvas, c, c.label());
            }
        });
        let target = Target {
            show: show.id,
            generation: show.attempts,
            canvas,
        };
        self.select(target);
        if ui.button("关闭节目预览").clicked() {
            *self = Self::default();
            return;
        }
        if self.worker.is_none() {
            match Worker::start(base, token, ui.ctx().clone()) {
                Ok(w) => self.worker = Some(w),
                Err(e) => {
                    ui.label(e.text);
                    return;
                }
            }
        }
        let w = self.worker.as_ref().unwrap();
        match w.recv.try_recv() {
            Ok((request, result)) => {
                self.pending = false;
                if request.target == target {
                    match result {
                        Ok(Received { reply, image }) => {
                            self.status.clear();
                            let frame = reply.sample_48k.zip(reply.age_ms).filter(|(s, age)| {
                                *s >= 0 && (0..PREVIEW_FRESH_MS as i64).contains(age)
                            });
                            if let Some((sample, age)) = frame {
                                let expires = request.began
                                    + Duration::from_millis(PREVIEW_FRESH_MS - age as u64);
                                if let Some(image) = image
                                    && expires > Instant::now()
                                {
                                    if let Some(pic) = &mut self.picture {
                                        pic.texture.set(image, egui::TextureOptions::LINEAR);
                                        pic.sample = sample;
                                        pic.expires = expires;
                                    } else {
                                        self.picture = Some(Picture {
                                            sample,
                                            expires,
                                            texture: ui.ctx().load_texture(
                                                "team-programme",
                                                image,
                                                egui::TextureOptions::LINEAR,
                                            ),
                                        });
                                    }
                                }
                            } else {
                                self.picture = None;
                            }
                        }
                        Err(e) => {
                            self.picture = None;
                            self.status = if e.status == Some(reqwest::StatusCode::CONFLICT) {
                                "等待本场执行端更新".into()
                            } else {
                                e.text
                            };
                        }
                    }
                }
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                *self = Self::default();
                ui.label("预览任务已结束");
                return;
            }
        }
        let now = Instant::now();
        if self.picture.as_ref().is_some_and(|p| p.expires <= now) {
            self.picture = None;
        }
        if !self.pending && self.next.is_none_or(|t| now >= t) {
            let request = Request {
                target,
                after: self.picture.as_ref().map(|p| p.sample),
                began: now,
            };
            self.pending = w.send.try_send(request).is_ok();
            self.next = Some(now + Duration::from_millis(700));
        }
        if let Some(p) = &self.picture {
            let size = p.texture.size_vec2();
            let scale = (ui.available_width() / size.x).min(1.);
            ui.image((p.texture.id(), size * scale));
            ui.label(format!("节目时间 {:.2} 秒", p.sample as f64 / 48000.));
        } else {
            ui.label(if self.status.is_empty() {
                "等待新节目画面"
            } else {
                &self.status
            });
        }
        ui.ctx().request_repaint_after(Duration::from_millis(180));
    }
}

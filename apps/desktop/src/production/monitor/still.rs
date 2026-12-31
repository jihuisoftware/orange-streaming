//! On-demand review of a full programme frame. The authenticated socket
//! carries no file name. Only the desk can choose a destination and save.
use crate::history::png::{self, Result, poll, task};
use eframe::egui;
use image::RgbaImage;
use orange_program::{
    canvas::Canvas,
    monitor_feed::{Still, StillHeader},
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    sync::{Arc, mpsc},
    time::Duration,
};

#[cfg(test)]
mod tests;

const CHANGED: &str = "节目状态已变化或当前画面不可用，请重新截取。";
const OFFLINE: &str = "无法读取节目画面，请检查媒体进程。";
type Endpoint = (SocketAddr, String);

struct Picture {
    at: u64,
    pixels: Arc<RgbaImage>,
}

fn receive(mut reader: impl BufRead, session: &str, request: Still) -> Result<Picture> {
    let mut line = Vec::new();
    (&mut reader)
        .take(4096)
        .read_until(b'\n', &mut line)
        .map_err(|_| OFFLINE)?;
    if line.last() != Some(&b'\n') {
        return Err(OFFLINE);
    }
    let header: StillHeader = serde_json::from_slice(&line).map_err(|_| CHANGED)?;
    if header.request != request || header.session_id != session {
        return Err(CHANGED);
    }
    // Only enum dimensions are accepted. A peer cannot choose an arbitrary
    // allocation size. The programme encoder consumes opaque RGB.
    let (w, h) = header.resolution.size(request.canvas);
    let mut data = vec![0; (w * h * 4) as usize];
    reader.read_exact(&mut data).map_err(|_| OFFLINE)?;
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    let pixels = RgbaImage::from_raw(w, h, data).ok_or(OFFLINE)?;
    Ok(Picture {
        at: header.sample_48k,
        pixels: Arc::new(pixels),
    })
}

fn capture((address, token): Endpoint, session: &str, request: Still) -> Result<Picture> {
    if !address.ip().is_loopback() || session.is_empty() || token.is_empty() {
        return Err(OFFLINE);
    }
    let mut stream =
        TcpStream::connect_timeout(&address, Duration::from_secs(1)).map_err(|_| OFFLINE)?;
    stream
        .set_write_timeout(Some(Duration::from_secs(1)))
        .map_err(|_| OFFLINE)?;
    stream
        .set_read_timeout(Some(Duration::from_secs(4)))
        .map_err(|_| OFFLINE)?;
    let cmd =
        json!({"token":token,"session_id":session,"command":"programme_still","request":request});
    writeln!(stream, "{cmd}").map_err(|_| OFFLINE)?;
    receive(BufReader::new(stream), session, request)
}

struct Review {
    session: String,
    request: Still,
    pending: Option<mpsc::Receiver<Result<Picture>>>,
    picture: Option<Picture>,
    texture: Option<egui::TextureHandle>,
    writing: Option<mpsc::Receiver<Result<()>>>,
    note: Option<Result<()>>,
}

impl Review {
    fn poll(&mut self) {
        if let Some(result) = self.pending.as_ref().and_then(poll) {
            self.pending = None;
            match result {
                Ok(pic) => self.picture = Some(pic),
                Err(e) => self.note = Some(Err(e)),
            }
        }
        if let Some(result) = self.writing.as_ref().and_then(poll) {
            self.writing = None;
            self.note = Some(result);
        }
    }

    fn save(&mut self, ctx: &egui::Context, dest: PathBuf) {
        if self.writing.is_none()
            && let Some(pic) = &self.picture
        {
            self.note = None;
            let pixels = Arc::clone(&pic.pixels);
            self.writing = Some(task(ctx, move || png::save(&pixels, &dest, || Ok(()))));
        }
    }

    fn show(&mut self, ui: &mut egui::Ui) -> bool {
        self.poll();
        if self.pending.is_some() {
            ui.spinner();
            ui.label("正在截取下一帧节目画面…");
        }
        if let Some(pic) = &self.picture {
            ui.strong(format!(
                "节目截图 · {} · {:.3} 秒",
                self.request.canvas.label(),
                pic.at as f64 / 48000.
            ));
            png::preview(ui, &mut self.texture, &pic.pixels);
            ui.weak("截图包含画面上的字幕、评论等信息。确认内容后再保存。");
            if self.writing.is_some() {
                ui.spinner();
                ui.label("正在保存截图…");
            } else if ui.button("另存节目截图 PNG…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("PNG", &["png"])
                    .set_file_name(format!(
                        "Orange-{}-{}.png",
                        self.request.canvas.key(),
                        pic.at
                    ))
                    .save_file()
            {
                self.save(ui.ctx(), path);
            }
        }
        match self.note {
            Some(Ok(())) => {
                ui.label("已保存节目截图。");
            }
            Some(Err(reason)) => {
                ui.colored_label(ui.visuals().warn_fg_color, reason);
            }
            None => {}
        }
        ui.add_enabled(self.writing.is_none(), egui::Button::new("关闭节目截图"))
            .clicked()
    }
}

#[derive(Default)]
pub(crate) struct Panel {
    review: Option<Review>,
}

impl Panel {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: &str,
        canvases: &[Canvas],
        gate: Option<u64>,
        scene: &Value,
        endpoint: impl FnOnce() -> Option<Endpoint>,
    ) {
        let cover = &scene["capture_cover"];
        let revision = cover["revision"].as_u64();
        let Some(standby) = gate.filter(|_| {
            !session.is_empty()
                && !canvases.is_empty()
                && (cover.is_null() || (revision.is_some() && cover["pending"] == false))
        }) else {
            self.review = None;
            return;
        };
        let key = |canvas| Still {
            canvas,
            standby,
            cover: revision,
        };
        if self.review.as_ref().is_some_and(|r| {
            r.session != session
                || !canvases.contains(&r.request.canvas)
                || r.request != key(r.request.canvas)
        }) {
            self.review = None;
        }
        if let Some(review) = &mut self.review {
            if review.show(ui) {
                self.review = None;
            }
            return;
        }
        let mut selected = None;
        ui.horizontal_wrapped(|ui| {
            for (canvas,label) in [(Canvas::Landscape,"截取横屏原帧"),(Canvas::Portrait,"截取竖屏原帧")] {
                if canvases.contains(&canvas) && ui.button(label)
                    .on_hover_text("读取下一帧编码前的节目画面，核对后可保存原尺寸 PNG。不会截取净版录像。").clicked() {
                    selected = Some(key(canvas));
                }
            }
        });
        if let Some(request) = selected
            && let Some(endpoint) = endpoint()
        {
            let id = session.to_owned();
            self.review = Some(Review {
                session: session.to_owned(),
                request,
                pending: Some(task(ui.ctx(), move || capture(endpoint, &id, request))),
                picture: None,
                texture: None,
                writing: None,
                note: None,
            });
        }
    }
}

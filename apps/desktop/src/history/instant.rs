//! Local replay controls shared by the independent desk and Windows rooms.
mod postroll;
use super::review;
use eframe::egui;
use orange_sessions::clips::{Clip, LIMIT, Operation, Request, WINDOWS};
use serde_json::Value;
use std::{
    path::Path,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) struct Live {
    session: String,
    run: u64,
    seconds: u32,
    submitted: Option<(u64, Instant)>,
    preview: Option<review::Replay>,
}

// The replay snapshot can outlive its recording run. Only offer a completed
// file from this run and never infer a path from the active recording segment.
fn saved(cache: &Value, run: u64) -> Option<Clip> {
    if cache["saving"] != false || !cache["last"]["error"].is_null() {
        return None;
    }
    let clip: Clip = serde_json::from_value(cache["last"]["clip"].clone()).ok()?;
    let path = Path::new(&clip.path);
    let name = path.file_name()?.to_str()?;
    (clip.run == run
        && run > 0
        && (1..=LIMIT).contains(&clip.number)
        && cache["count"] == clip.number
        && clip.bytes >= 64
        && clip.frames > 0
        && WINDOWS.contains(&clip.requested_seconds)
        && (1..=u64::from(clip.requested_seconds) * 1000 + 500).contains(&clip.duration_ms)
        && path.is_absolute()
        && name.starts_with("Orange-Replay-")
        && name.ends_with(".mp4"))
    .then_some(clip)
}

impl Live {
    #[cfg(all(test, any(windows, target_os = "macos")))]
    pub(crate) fn observation(&self) -> Option<Value> {
        self.preview.as_ref().map(|p| p.observation())
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        rec: &Value,
        enabled: bool,
    ) -> Option<Request> {
        let cache = &rec["replay"];
        let (Some(session), Some(run), Some(revision), Some(seen_ms), Some(seconds)) = (
            session.filter(|s| !s.is_empty()),
            rec["run"].as_u64(),
            cache["revision"].as_u64(),
            cache["seen_ms"].as_u64(),
            cache["seconds"].as_u64(),
        ) else {
            *self = Self::default();
            return None;
        };
        if self.session != session || self.run != run {
            *self = Self {
                session: session.into(),
                run,
                seconds: 30,
                submitted: None,
                preview: None,
            };
        }
        if self
            .submitted
            .is_some_and(|(v, t)| v != revision || t.elapsed() >= Duration::from_secs(3))
        {
            self.submitted = None;
        }
        let mut op = None;
        let allowed = enabled && self.submitted.is_none();
        let recording = rec["state"] == "recording" && rec["segment_video_ms"].is_u64();
        let full = cache["count"]
            .as_u64()
            .is_some_and(|n| n >= u64::from(LIMIT));
        let saving = cache["saving"] == true;
        if seconds == 0 && recording && !full {
            ui.horizontal_wrapped(|ui| {
                ui.label("即时回放");
                egui::ComboBox::from_id_salt("instant-window")
                    .selected_text(format!("最近 {} 秒", self.seconds))
                    .show_ui(ui, |ui| {
                        for seconds in WINDOWS {
                            ui.selectable_value(
                                &mut self.seconds,
                                seconds,
                                format!("最近 {seconds} 秒"),
                            );
                        }
                    });
                let hint = "从下一个关键帧开始缓存录像画面和录制音轨。暂停录制会清空缓存。";
                if ui
                    .add_enabled(allowed, egui::Button::new("开启缓存"))
                    .on_hover_text(hint)
                    .clicked()
                {
                    op = Some(Operation::Enable {
                        seconds: self.seconds,
                    });
                }
            });
        }
        if seconds > 0 {
            let ready = allowed && recording && cache["ready"] == true && !saving && !full;
            let shortcut = ready
                && !ui.ctx().wants_keyboard_input()
                && ui.input(|i| {
                    i.focused
                        && i.events.iter().any(|event| {
                            matches!(
                                event,
                                egui::Event::Key {
                                    key: egui::Key::F4,
                                    pressed: true,
                                    repeat: false,
                                    modifiers,
                                    ..
                                } if modifiers.is_none()
                            )
                        })
                });
            ui.horizontal_wrapped(|ui| {
                let span = cache["available_ms"].as_u64().unwrap_or_default();
                let mb = cache["bytes"].as_u64().unwrap_or_default() as f64 / 1048576.;
                ui.label(format!(
                    "回放缓存 · {:.1} / {seconds} 秒 · {mb:.1} MiB",
                    span as f64 / 1000.
                ));
                let hint = "把当前缓存的画面和录制音轨另存为 MP4，保存在本次录像目录。";
                if ui
                    .add_enabled(ready, egui::Button::new("保存回放  F4"))
                    .on_hover_text(hint)
                    .clicked()
                    || shortcut
                {
                    op = Some(Operation::Save);
                }
                if ui
                    .add_enabled(allowed, egui::Button::new("关闭并清空"))
                    .clicked()
                {
                    op = Some(Operation::Disable);
                }
            });
            if let Some(action) = postroll::controls(ui, cache, seconds, allowed, ready) {
                op = Some(action);
            }
            if !full && cache["ready"] != true && !saving {
                ui.weak("等待新的关键帧和声音。暂停录制或来源断开会清空缓存。");
            }
            ui.weak("按关键帧取整，录制音轨可能与推流不同。另存的 MP4 不参与滚动清理。");
        }
        if full {
            ui.weak("本场回放保存次数已达上限。");
        }
        let viewing = matches!(
            rec["state"].as_str(),
            Some("recording" | "pausing" | "paused" | "waiting_keyframe")
        );
        if !viewing {
            self.preview = None;
        }
        let last = &cache["last"];
        if let Some(reason) = cache["notice"].as_str() {
            ui.colored_label(ui.visuals().warn_fg_color, reason);
        }
        if saving && cache["collecting"].is_object() {
            ui.weak("暂停、停录、关闭缓存或来源中断将取消本次延后保存。");
        } else if saving {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label("正在另存回放…");
            });
        } else if let Some(reason) = last["error"].as_str() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("回放未保存 · {reason}"),
            );
        } else if let Some(path) = last["clip"]["path"].as_str() {
            let clip = &last["clip"];
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "回放 #{} 已保存 · {:.2} 秒",
                    clip["number"],
                    clip["duration_ms"].as_u64().unwrap_or_default() as f64 / 1000.
                ))
                .on_hover_text(path);
                if viewing && let Some(target) = saved(cache,run)
                    && self.preview.as_ref().is_none_or(|p| p.clip.number != target.number) {
                    let label = if self.preview.is_some() {"查看最新回放"} else {"静音查看回放"};
                    let open = ui.push_id((session,run,target.number), |ui| {
                        ui.small_button(label)
                            .on_hover_text("仅本机查看已保存的录像，不切入节目。共享屏幕时请避开预览窗口。").clicked()
                    }).inner;
                    if open {
                        self.preview = Some(review::Replay::open(ui.ctx(),target));
                    }
                }
                if ui.small_button("复制回放路径").clicked() {
                    ui.ctx().copy_text(path.into());
                }
            });
            if last["registered"] != true {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "未确认场次登记，请复制回放路径。",
                );
            }
        }
        if let Some(preview) = &mut self.preview {
            let close = ui
                .horizontal_wrapped(|ui| {
                    ui.strong(format!("静音预览 #{}", preview.clip.number));
                    ui.small_button("关闭回放预览").clicked()
                })
                .inner;
            if close
                || !preview.window(
                    ui,
                    session,
                    rec["reserve_mib"].as_u64().and_then(|n| n.try_into().ok()),
                )
            {
                self.preview = None;
            }
        }
        let operation = op?;
        self.submitted = Some((revision, Instant::now()));
        Some(Request {
            run,
            revision,
            seen_ms,
            operation,
        })
    }
}

#[derive(Default)]
pub(super) struct Archive {
    id: String,
    page: usize,
}
impl Archive {
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        clips: &[Clip],
        ended: bool,
        player: &mut review::Panel,
    ) {
        const PAGE: usize = 10;
        if self.id != id {
            self.id = id.into();
            self.page = 0;
        }
        let pages = clips.len().div_ceil(PAGE);
        if pages == 0 {
            return;
        }
        self.page = self.page.min(pages - 1);
        egui::CollapsingHeader::new(format!("即时回放 · {} 段", clips.len()))
            .id_salt(("instant-replays", id))
            .default_open(true)
            .show(ui, |ui| {
                ui.weak("单独保存的 MP4，不随原录像滚动清理。");
                if pages > 1 {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(self.page > 0, egui::Button::new("上一页回放"))
                            .clicked()
                        {
                            self.page -= 1;
                        }
                        ui.label(format!("{} / {pages}", self.page + 1));
                        if ui
                            .add_enabled(self.page + 1 < pages, egui::Button::new("下一页回放"))
                            .clicked()
                        {
                            self.page += 1;
                        }
                    });
                }
                for c in clips.iter().skip(self.page * PAGE).take(PAGE) {
                    ui.push_id(("instant", c.number), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!("回放 #{} · 录制 {}", c.number, c.run));
                            ui.label(format!(
                                "{:.2} 秒 · {} 帧 · {:.2} MiB",
                                c.duration_ms as f64 / 1000.,
                                c.frames,
                                c.bytes as f64 / 1048576.
                            ))
                            .on_hover_text(&c.path);
                            if ended {
                                player.control(ui, Path::new(&c.path));
                            }
                            if ui.small_button("复制回放路径").clicked() {
                                ui.ctx().copy_text(c.path.clone());
                            }
                        });
                    });
                }
            });
    }
}

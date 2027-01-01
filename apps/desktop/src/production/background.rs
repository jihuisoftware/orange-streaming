//! Reconnect only after the studio has acquired this room's draft lock.
//! Never recreate an output, capture binding or chat authorization on reopen.
use super::*;

#[derive(Default)]
pub(super) struct Background {
    checked: bool,
    checking: Option<mpsc::Receiver<Result<Option<worker::Attachment>, &'static str>>>,
    pub retry: bool,
    pub attached: bool,
    pub canvas: Option<Canvas>,
    pub review: Option<bool>,
}

impl Panel {
    pub(crate) fn find_background(
        &mut self,
        root: &std::path::Path,
        ctx: &egui::Context,
        editor: &mut Editor,
    ) {
        if self.busy() {
            return;
        }
        if !self.background.checked {
            self.background.checked = true;
            self.background.retry = false;
            if !root.join("studio.sqlite3").is_file() {
                return;
            }
            let dir = root.to_path_buf();
            let room = self.room_id;
            let ctx = ctx.clone();
            let (tx, rx) = mpsc::channel();
            self.background.checking = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(worker::Attachment::discover(dir, room));
                ctx.request_repaint();
            });
        }
        if let Some(rx) = &self.background.checking {
            let result = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Err("后台连接任务已退出"),
                Ok(result) => result,
            };
            self.background.checking = None;
            match result {
                Ok(None) => {}
                Ok(Some(attachment)) => {
                    if let Err(e) = self.attach(attachment, ctx.clone(), editor) {
                        self.background.retry = true;
                        self.note = e.into();
                        self.open = true;
                    }
                }
                Err(e) => {
                    self.background.retry = true;
                    self.note = format!("本房间可能仍在后台播出。{e}。请核对场次记录，稍后重试。");
                    self.open = true;
                }
            }
        }
    }

    pub(super) fn waiting(&mut self, ui: &mut egui::Ui) -> bool {
        if self.background.checking.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("正在核对后台场次…");
            });
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return true;
        }
        if self.background.retry && !self.busy() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.note);
            if ui.button("重新检查并连接后台").clicked() {
                self.background.checked = false;
                self.note.clear();
                ui.ctx().request_repaint();
            }
            return true;
        }
        false
    }

    pub(super) fn attach(
        &mut self,
        link: worker::Attachment,
        ctx: egui::Context,
        editor: &mut Editor,
    ) -> Result<(), &'static str> {
        if self.busy() || link.brief.room != self.room_id {
            return Err("后台房间不匹配");
        }
        let token = link.token();
        let number = link.number;
        let external = link.brief.input_key.is_some();
        let host = link.brief.host_enabled;
        let review = link.brief.review_required;
        let canvas = link.brief.recording_canvas;
        let targets = link
            .brief
            .targets
            .iter()
            .map(|t| Destination {
                platform: t.platform,
                canvas: t.canvas.unwrap_or_default(),
                ..Default::default()
            })
            .collect();
        let run = link.attach(ctx)?;
        self.token = token;
        #[cfg(any(windows, unix))]
        editor.use_capture_scope(&orange_capture::Scope::new(&self.token, self.exe.clone()));
        let catalog = run.state().snapshot["material_qa"]["catalog"]
            .as_str()
            .map(str::to_owned);
        self.active = Some(run);
        // An attached programme has its own immutable routes. Never restore
        // a different draft's keys after bringing this controller back.
        self.parked.clear();
        #[cfg(any(windows, target_os = "macos"))]
        self.saved_targets.cancel();
        self.publication = Default::default();
        self.defer_publish = false;
        self.destinations = targets;
        self.target_revision += 1;
        self.planner = Default::default();
        self.external = external;
        self.host.enabled = host;
        self.recording = None;
        self.review = None;
        self.viewer = Default::default();
        self.timer = Default::default();
        self.playlist.clear_review();
        self.chat = chat::Desk::new(&self.destinations, number);
        if host
            && !external
            && let Some(expected) = catalog
        {
            let approved = orange_program::materials::Catalog {
                cards: self.host.studio_materials().to_vec(),
            }
            .published();
            if !approved.cards.is_empty() && approved.broadcast_digest() == expected {
                self.chat.bind_materials(&approved.cards);
            }
        }
        self.speaker.new_session();
        self.ending = false;
        self.resume = None;
        self.background.attached = true;
        self.background.retry = false;
        self.background.canvas = canvas;
        self.background.review = Some(review);
        self.note.clear();
        self.open = true;
        Ok(())
    }

    pub(crate) fn keep_running(&mut self, ctx: &egui::Context) -> Result<(), &'static str> {
        let run = self.active.as_ref().ok_or("未找到活动场次")?;
        self.chat.release(run)?;
        self.speaker.guard_voice(ctx, None);
        self.viewer = Default::default();
        run.preview(None);
        run.detach(!self.external && self.host.enabled)
    }
    pub(crate) fn may_keep(&self) -> bool {
        !self.ending && self.active.as_ref().is_some_and(|run| !run.stopping())
    }
    pub(crate) fn background_exit(&self) -> (bool, bool, Option<&'static str>) {
        self.active
            .as_ref()
            .map_or((false, false, None), worker::Run::background_state)
    }
}

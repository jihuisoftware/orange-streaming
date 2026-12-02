use eframe::egui;
use orange_program::team::{Action, Console, LiveCue, Show};

#[derive(Default)]
pub struct Panel {
    current: Option<Console>,
    text: String,
    model: String,
    review: String,
    retry: Option<(Vec<u8>, String)>,
}
impl Panel {
    pub fn id(&self) -> Option<i64> {
        self.current.as_ref().map(|c| c.show)
    }
    pub fn set(&mut self, c: Console) {
        let changed = self
            .current
            .as_ref()
            .is_none_or(|old| (old.show, old.generation) != (c.show, c.generation));
        if changed {
            self.text.clear();
            self.retry = None;
        }
        if changed
            || self
                .current
                .as_ref()
                .is_none_or(|old| old.turn != c.turn || old.draft != c.draft)
        {
            self.review = c.draft.clone().unwrap_or_default();
        }
        self.current = Some(c);
    }
    pub fn show(&mut self, ui: &mut egui::Ui, s: &Show, status: &mut String) -> Option<Action> {
        if self.id() != Some(s.id) {
            return ui
                .button("打开团队直播中控")
                .clicked()
                .then_some(Action::Console { id: s.id });
        }
        let c = self.current.as_ref()?;
        if c.generation != s.attempts {
            return Some(Action::Console { id: s.id });
        }
        ui.label(format!(
            "执行代次 {} · 语音状态 {} · 模型请求剩余 {} 次",
            c.generation, c.state, c.remaining_calls
        ));
        if ui.button("刷新中控").clicked() {
            return Some(Action::Console { id: s.id });
        }
        ui.label("发言或问题");
        ui.add(
            egui::TextEdit::multiline(&mut self.text)
                .desired_rows(2)
                .char_limit(2000),
        );
        ui.label("执行端已安装的 Ollama 模型");
        ui.text_edit_singleline(&mut self.model);
        let mut cue = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.text.trim().is_empty(), egui::Button::new("直接播报"))
                .clicked()
            {
                cue = Some(LiveCue::Speak {
                    text: self.text.trim().into(),
                });
            }
            if ui
                .add_enabled(
                    c.remaining_calls > 0
                        && !self.model.trim().is_empty()
                        && !self.text.trim().is_empty()
                        && self.text.chars().count() <= 800,
                    egui::Button::new("交给角色回答"),
                )
                .clicked()
            {
                cue = Some(LiveCue::Ask {
                    model: self.model.trim().into(),
                    question: self.text.trim().into(),
                });
            }
            if ui.button("打断本场播报").clicked() {
                cue = Some(LiveCue::Interrupt);
            }
        });
        if c.state == "awaiting_review" && c.draft.is_some() {
            ui.label("待审回答");
            ui.text_edit_multiline(&mut self.review);
            if ui
                .add_enabled(
                    !self.review.trim().is_empty(),
                    egui::Button::new("批准编辑稿"),
                )
                .clicked()
            {
                cue = Some(LiveCue::Review {
                    turn: c.turn,
                    text: Some(self.review.trim().into()),
                });
            }
            if ui.button("丢弃回答").clicked() {
                cue = Some(LiveCue::Review {
                    turn: c.turn,
                    text: None,
                });
            }
        }
        if let Some(last) = c.requests.first() {
            ui.label(format!(
                "最近指令 #{} · {} · {}",
                last.id, last.kind, last.state
            ));
        }
        let cue = cue?;
        let fingerprint = serde_json::to_vec(&(s.id, s.attempts, &cue)).unwrap();
        if self
            .retry
            .as_ref()
            .is_none_or(|(last, _)| last != &fingerprint)
        {
            self.retry = crate::secrets::token().ok().map(|key| (fingerprint, key));
        }
        let Some((_, key)) = &self.retry else {
            *status = "无法生成指令编号".into();
            return None;
        };
        Some(Action::LiveCue {
            id: s.id,
            generation: s.attempts,
            request_id: key.clone(),
            cue,
        })
    }
    pub fn accepted(&mut self) {
        self.retry = None;
    }
}

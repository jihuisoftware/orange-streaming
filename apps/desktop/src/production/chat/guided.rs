//! Guided operator replies. A single selection is frozen at submission.
//! Normal questions, chat collectors and automatic dictation never reuse it.
use super::{Desk, answers, sources::list};
use eframe::egui;
use orange_program::materials::{
    Catalog,
    guided::{Binding, Draft},
};
use serde_json::{Value, json};

#[cfg(test)]
mod tests;

#[derive(PartialEq, Eq, Clone)]
struct Scope {
    session: String,
    host: u64,
    standby: u64,
    scene: u64,
    renderer: u32,
    prior: u64,
    digest: String,
}

impl Scope {
    fn read(desk: &Desk, s: &Value) -> Option<Self> {
        if s["material_qa"]["version"] != 1
            || desk.library.cards.is_empty()
            || s["material_qa"]["catalog"].as_str()? != desk.catalogue_digest
            || s["source"] != "publishing"
            || s["standby"]["active"] != false
            || s["standby"]["pending"] != false
            || s["standby"]["fallback"] == true
            || s["handoff"]["human"] != false
            || s["handoff"]["pending"] != false
            || s["mix"]["question_input"]["ticket"]
                .as_u64()
                .is_some_and(|t| t > 0)
        {
            return None;
        }
        let (scene, pid) = if s["mode"] == "native" && s["programme"]["rendering"] == true {
            (0, s["programme"]["renderer_pid"].as_u64()?)
        } else if s["mode"] == "scene"
            && s["scene"]["pending"] == false
            && s["scene"]["host_present"] == true
        {
            (
                s["scene"]["version"].as_u64()?,
                s["scene"]["renderer_pid"].as_u64()?,
            )
        } else {
            return None;
        };
        Some(Self {
            session: s["session_id"].as_str()?.into(),
            host: s["handoff"]["revision"].as_u64()?,
            standby: s["standby"]["revision"].as_u64()?,
            scene,
            renderer: u32::try_from(pid).ok().filter(|p| *p > 0)?,
            prior: s["cue"]["generation"].as_u64().unwrap_or(0),
            digest: desk.catalogue_digest.clone(),
        })
    }
    fn binding(&self, library: &Catalog, slots: &[u8]) -> Option<Binding> {
        Some(Binding {
            scene: self.scene,
            renderer: self.renderer,
            host: self.host,
            standby: self.standby,
            prior: self.prior,
            sources: library.pick(slots)?,
        })
    }
    fn review(&self, desk: &Desk, cue: &Value) -> Option<(Binding, Catalog)> {
        let guide: Binding = serde_json::from_value(cue["guide"].clone()).ok()?;
        if guide.scene != self.scene
            || guide.host != self.host
            || guide.renderer != self.renderer
            || guide.standby != self.standby
            || guide.prior >= self.prior
            || !cue["comment"].is_null()
            || cue["picked_slots"] != json!(guide.sources.slots)
        {
            return None;
        }
        let cards = desk.library.resolve(&guide.sources)?;
        let codes = cards.iter().map(|c| &c.code).collect::<Vec<_>>();
        if cue["material_refs"] != json!(codes) {
            return None;
        }
        Some((
            guide,
            Catalog {
                cards: cards.into_iter().cloned().collect(),
            },
        ))
    }
}

struct Selection {
    scope: Scope,
    slots: Vec<u8>,
    filter: String,
    model: String,
    question: String,
    error: bool,
}
impl Selection {
    fn compose(&self, library: &Catalog, model: bool) -> Option<Value> {
        let guide = self.scope.binding(library, &self.slots)?;
        let draft = if model {
            Draft::Model {
                model: self.model.trim().to_owned(),
                question: self.question.trim().to_owned(),
            }
        } else {
            Draft::Manual {}
        };
        draft
            .valid()
            .then(|| json!({"command":"material_question","guide":guide,"draft":draft}))
    }
    fn show(&mut self, ui: &mut egui::Ui, library: &Catalog, enabled: bool) -> Option<Value> {
        ui.weak("选择 1 至 3 条已审资料。人工拟答无需模型。模型只使用本次指定资料，不读写连续问答记忆。两种方式均需审核。");
        ui.add(
            egui::TextEdit::multiline(&mut self.question)
                .char_limit(800)
                .desired_width(f32::INFINITY)
                .desired_rows(2)
                .hint_text("输入本次问题（人工拟答可留空）"),
        );
        list::show(
            ui,
            &self.question,
            library,
            &mut self.slots,
            &mut self.filter,
        );
        ui.add(
            egui::TextEdit::singleline(&mut self.model)
                .char_limit(256)
                .hint_text("本机模型名称（可选）"),
        );
        ui.weak("选择模型拟答后，问题和所选资料的名称、事实会发给本机模型。");
        let mut cmd = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    enabled && !self.slots.is_empty(),
                    egui::Button::new("按资料人工拟答"),
                )
                .clicked()
            {
                cmd = self.compose(library, false);
            }
            let can_ask = enabled
                && !self.slots.is_empty()
                && !self.question.trim().is_empty()
                && !self.model.trim().is_empty();
            if ui
                .add_enabled(can_ask, egui::Button::new("按资料生成待审回答"))
                .clicked()
            {
                cmd = self.compose(library, true);
                self.error = cmd.is_none();
            }
        });
        if let Some(value) = &mut cmd {
            let Ok(id) = crate::production::nonce() else {
                self.error = true;
                return None;
            };
            value["request_id"] = id.into();
        }
        if self.error {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "未提交，请核对本机模型名称和问题后重试。",
            );
        }
        cmd
    }
}

// Never recover the original question from a worker. Only the desk that
// submitted this request can display its local wording during review.
struct Sent {
    id: String,
    session: String,
    prior: u64,
    text: String,
    at: std::time::Instant,
}

#[derive(Default)]
pub(crate) struct Panel {
    sent: Option<Sent>,
    selection: Option<Selection>,
    review: Option<(Scope, Binding, String)>,
}
impl Panel {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        desk: &Desk,
        s: &Value,
        model: &str,
        enabled: bool,
    ) -> (bool, Option<Value>) {
        let cue = &s["cue"];
        let scope = Scope::read(desk, s);
        if self.sent.as_ref().is_some_and(|note| {
            s["session_id"] != note.session
                || if cue["guide_id"] == note.id {
                    !matches!(cue["state"].as_str(), Some("thinking" | "awaiting_review"))
                } else {
                    cue["generation"].as_u64().unwrap_or(0) != note.prior
                        || note.at.elapsed() > std::time::Duration::from_secs(5)
                }
        }) {
            self.sent = None;
        }
        if cue["guide"].is_object()
            && matches!(cue["state"].as_str(), Some("thinking" | "awaiting_review"))
        {
            self.selection = None;
            return (
                true,
                ui.push_id(("material-review", cue["generation"].as_u64()), |ui| {
                    ui.group(|ui| self.review(ui, desk, cue, scope, enabled))
                        .inner
                })
                .inner,
            );
        }
        self.review = None;
        let Some(scope) = scope
            .filter(|_| s["dialogue_memory"]["busy"] == false && cue["state"] != "awaiting_review")
        else {
            self.selection = None;
            return (false, None);
        };
        if self.selection.as_ref().is_some_and(|v| v.scope != scope) {
            self.selection = None;
        }
        let mut open = self.selection.is_some();
        ui.add_enabled_ui(enabled, |ui| ui.toggle_value(&mut open, "指定资料问答"));
        if !open {
            self.selection = None;
            return (false, None);
        }
        let pick = self.selection.get_or_insert_with(|| Selection {
            scope,
            model: model.into(),
            slots: vec![],
            filter: String::new(),
            question: String::new(),
            error: false,
        });
        let result = ui
            .push_id("operator-materials", |ui| {
                ui.group(|ui| pick.show(ui, &desk.library, enabled)).inner
            })
            .inner;
        if let Some(cmd) = &result {
            self.sent = Some(Sent {
                id: cmd["request_id"].as_str().unwrap_or_default().into(),
                session: pick.scope.session.clone(),
                prior: pick.scope.prior,
                text: pick.question.trim().into(),
                at: std::time::Instant::now(),
            });
            self.selection = None;
        }
        (true, result)
    }

    fn review(
        &mut self,
        ui: &mut egui::Ui,
        desk: &Desk,
        cue: &Value,
        scope: Option<Scope>,
        enabled: bool,
    ) -> Option<Value> {
        ui.strong("指定资料问答 · 仅本次");
        if let Some(note) = self
            .sent
            .as_ref()
            .filter(|v| cue["guide_id"] == v.id && !v.text.is_empty())
        {
            ui.label(format!("本机问题 · {}", note.text));
        }
        let generation = cue["generation"].as_u64()?;
        let discard = json!({"command":"review","generation":generation,"text":null});
        let Some((scope, guide, library)) =
            scope.and_then(|s| s.review(desk, cue).map(|(g, c)| (s, g, c)))
        else {
            self.review = None;
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "资料版本、主持或场景已变化，不能批准。请丢弃并重新选择。",
            );
            return (cue["state"] == "awaiting_review"
                && ui
                    .add_enabled(enabled, egui::Button::new("丢弃回答"))
                    .clicked())
            .then_some(discard);
        };
        if cue["state"] == "thinking" {
            self.review = None;
            ui.label("正在根据指定资料生成回答");
            return ui.add_enabled(enabled,egui::Button::new("停止生成，转人工拟答")).clicked()
                .then(||json!({"command":"take_material_draft","generation":generation,"guide":guide}));
        }
        if !matches!(&self.review,Some((saved,b,_)) if *saved==scope && *b==guide) {
            self.review = Some((scope, guide.clone(), cue["draft"].as_str()?.into()));
        }
        let (_, _, text) = self.review.as_mut()?;
        let ms = cue["review_remaining_ms"].as_u64().unwrap_or(0);
        ui.weak(format!(
            "审核剩余 {} 秒 · 请核对商品、价格和适用条件。",
            ms.div_ceil(1000)
        ));
        if cue["draft_recovery"] == "model_error" {
            ui.strong("模型未能生成回答，请人工拟答或丢弃。");
        }
        egui::ScrollArea::vertical()
            .max_height(150.)
            .id_salt("guided-facts")
            .show(ui, |ui| {
                for card in &library.cards {
                    ui.strong(format!(
                        "{} · {} · {}",
                        card.kind.label(),
                        card.code,
                        card.title
                    ));
                    ui.label(&card.facts);
                }
            });
        answers::choices(ui, text, &library, &[], generation);
        ui.add(
            egui::TextEdit::multiline(text)
                .desired_width(f32::INFINITY)
                .desired_rows(3)
                .char_limit(2000),
        );
        ui.weak("批准的文字会进入当前节目和录像。不会向聊天室发帖。");
        ui.horizontal_wrapped(|ui|{
            if ui.add_enabled(enabled&&ms>0&&!text.trim().is_empty(),egui::Button::new("批准资料答复并播报")).clicked(){
                Some(json!({"command":"review","generation":generation,"guide":guide,"text":text.trim()}))
            }else if ui.add_enabled(enabled,egui::Button::new("丢弃回答")).clicked(){Some(discard)}
            else{None}
        }).inner
    }
}

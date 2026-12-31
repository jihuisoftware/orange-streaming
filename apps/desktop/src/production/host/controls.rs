pub(super) mod dictation;
pub(super) mod model;
use crate::production::{nonce, worker::Run};
use eframe::egui;
use serde_json::{Value, json};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

struct Waiting {
    revision: u64,
    human: bool,
    started: Instant,
    ack: mpsc::Receiver<Result<(), &'static str>>,
    accepted: bool,
}

#[derive(Default)]
pub(crate) struct Live {
    waiting: Option<Waiting>,
    review: Option<(u64, u64, String)>,
    line: String,
    model: model::Model,
    question: String,
    independent_question: bool,
    guided: crate::production::chat::guided::Panel,
    clear_memory: Option<(u64, u64)>,
    voice: dictation::Voice,
    voice_allowed: bool,
    error: Option<&'static str>,
}

fn interruption_summary(stats: &Value) -> Option<(String, bool)> {
    let count = stats["audible"].as_u64().filter(|n| (1..=30).contains(n))?;
    let median = stats["p50_us"].as_u64()?;
    let p95 = stats["p95_us"].as_u64().filter(|n| *n >= median)?;
    let note = if count < 20 { " · 不足 20 次" } else { "" };
    Some((
        format!(
            "最近 {count} 次有声打断 · 本机停声 P50 {:.1} ms · P95 {:.1} ms{note}",
            median as f64 / 1000.,
            p95 as f64 / 1000.
        ),
        p95 > 250000,
    ))
}

fn gate(s: &Value) -> Option<u64> {
    if s["source"] != "publishing"
        || s["standby"]["active"] != false
        || s["standby"]["pending"] != false
        || s["handoff"]["pending"] != false
        || s["handoff"]["human"] != false
    {
        return None;
    }
    s["handoff"]["revision"].as_u64()
}
fn present(s: &Value) -> bool {
    s["scene"]["pending"] == false
        && s["scene"]["renderer_pid"].is_number()
        && s["scene"]["host_present"] == true
}
fn cue_state(state: &str) -> &'static str {
    match state {
        "thinking" => "本机模型正在回答",
        "synthesizing" => "正在合成语音",
        "speaking" => "正在播报",
        "awaiting_review" => "等待审核",
        "approved" => "已批准",
        "rejected" => "已丢弃",
        "expired" => "已超时",
        "cancelled" => "已打断",
        "failed" => "播报失败",
        "finished" => "已播完",
        _ => "待机",
    }
}
fn script_controls(ui: &mut egui::Ui, s: &Value) -> Option<Value> {
    let sheet = &s["rundown"];
    let segments = sheet["segments"].as_array()?;
    let rev = sheet["revision"].as_u64()?;
    let state = sheet["state"].as_str()?;
    let title = sheet["index"]
        .as_u64()
        .and_then(|n| segments.get(n as usize))
        .and_then(|v| v["title"].as_str())
        .unwrap_or("节目单");
    let status = match state {
        "completed" => "已播完",
        "pausing" => "正在暂停",
        "paused" => "已暂停",
        "held" => "等待继续",
        "interrupted" => "插播中",
        "playing" => "播报中",
        "failed" => "合成失败",
        "waiting_output" => "等待输出",
        _ => "准备中",
    };
    let mut op = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(format!(
            "{title} · {status} · {:.1} 秒",
            sheet["position_ms"].as_u64().unwrap_or(0) as f64 / 1000.
        ));
        let resume = matches!(state, "completed" | "paused" | "held" | "failed");
        let label = if state == "completed" {
            "从头播报"
        } else if resume {
            "继续节目"
        } else {
            "暂停节目"
        };
        if ui
            .add_enabled(state != "pausing", egui::Button::new(label))
            .clicked()
        {
            op = Some(json!({"action":if resume{"resume"}else{"pause"}}));
        }
        if ui
            .add_enabled(state != "completed", egui::Button::new("跳过本段"))
            .clicked()
        {
            op = Some(json!({"action":"skip"}));
        }
        egui::ComboBox::from_id_salt("studio-queue")
            .selected_text("跳到指定段落")
            .show_ui(ui, |ui| {
                for (i, seg) in segments.iter().enumerate() {
                    if ui
                        .selectable_label(
                            false,
                            format!("{} · {}", i + 1, seg["title"].as_str().unwrap_or_default()),
                        )
                        .clicked()
                    {
                        op = Some(json!({"action":"jump","index":i}));
                    }
                }
            });
    });
    if let Some(error) = sheet["error"].as_str() {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    op.map(|operation| json!({"command":"script","revision":rev,"operation":operation}))
}

impl Live {
    pub(crate) fn new_session(&mut self) {
        let model = std::mem::take(&mut self.model);
        *self = Self {
            model,
            ..Default::default()
        };
    }
    pub(crate) fn model_threads(&self) -> usize {
        self.model.threads().unwrap_or(0)
    }
    pub(in crate::production) fn last_warm(&self) -> Option<(&str, Duration)> {
        self.model.last_warm()
    }
    #[cfg(test)]
    pub(in crate::production) fn set_test_threads(&mut self, n: usize) {
        self.model.change_budget(n);
    }
    pub(crate) fn prepare_model(&mut self, ui: &mut egui::Ui) {
        ui.collapsing("本机问答模型 · 可选预热", |ui| {
            ui.weak("仅连接本机 Ollama。预热会占用内存，不会提交问题或开启麦克风。");
            self.model.settings(ui);
            self.model.show(ui);
        });
    }
    #[cfg(test)]
    pub(in crate::production) fn warm_test(&mut self, name: &str) -> Duration {
        self.model.warm_test(name)
    }
    #[cfg(all(windows, test))]
    pub(in crate::production) fn microphone_fixture(&mut self, text: &str) -> Duration {
        self.voice.fixture(text)
    }
    #[cfg(all(windows, test))]
    pub(in crate::production) fn collecting_fixture(&self) -> bool {
        self.voice.fixture_ready()
    }
    #[cfg(all(windows, test))]
    pub(in crate::production) fn synthetic_question(&mut self) -> String {
        let pcm = orange_voice::programme_pcm("请问，这个杯子是什么颜色？", &|| false)
            .unwrap()
            .unwrap();
        let start = Instant::now();
        let text = dictation::transcribe(&pcm, || false).unwrap().unwrap();
        eprintln!(
            "Synthetic question transcription {} ms: {text}",
            start.elapsed().as_millis()
        );
        assert!(text.contains("颜色") || text.contains("杯"));
        self.question = text;
        // Test operator supplies the exact catalogue name before submission.
        self.question.insert_str(0, "试播杯，");
        self.question.clone()
    }
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn monitoring_pause(&self) -> bool {
        self.voice.monitoring_pause()
    }
    pub(crate) fn guard_voice(&mut self, ctx: &egui::Context, snapshot: Option<&Value>) {
        self.model.tick(ctx);
        self.voice_allowed = self.waiting.is_none() && snapshot.is_some();
        self.voice
            .guard(ctx, snapshot.filter(|_| self.voice_allowed));
    }
    pub(in crate::production) fn selection_revision(&self, s: &Value) -> Option<u64> {
        if self.waiting.is_some()
            || !present(s)
            || matches!(
                s["cue"]["state"].as_str(),
                Some("thinking" | "synthesizing" | "speaking" | "approved" | "awaiting_review")
            )
        {
            return None;
        }
        gate(s)
    }
    pub(crate) fn change(&mut self, run: &Run, s: &Value, human: bool) {
        self.change_to(run, s, human, None);
    }
    fn change_to(
        &mut self,
        run: &Run,
        s: &Value,
        human: bool,
        target: Option<crate::programme::handback::Target>,
    ) {
        if self.waiting.is_some()
            || s["source"] != "publishing"
            || s["standby"]["active"] != false
            || s["standby"]["pending"] != false
            || s["handoff"]["pending"] != false
            || s["handoff"]["human"] != !human
        {
            return;
        }
        let Some(revision) = s["handoff"]["revision"].as_u64() else {
            return;
        };
        self.review = None;
        self.error = None;
        self.voice.cancel();
        match run.handoff(revision, human, target) {
            Ok(ack) => {
                self.waiting = Some(Waiting {
                    revision,
                    human,
                    started: Instant::now(),
                    ack,
                    accepted: false,
                })
            }
            Err(e) => self.error = Some(e),
        }
    }
    fn poll(&mut self, s: &Value) {
        let Some(w) = &mut self.waiting else {
            return;
        };
        if !w.accepted {
            match w.ack.try_recv() {
                Ok(Ok(())) => w.accepted = true,
                Ok(Err(e)) => {
                    self.error = Some(e);
                    self.waiting = None;
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("交接请求中断，请核对节目状态");
                    self.waiting = None;
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let state = &s["handoff"];
        if w.accepted
            && state["revision"]
                .as_u64()
                .is_some_and(|rev| rev > w.revision)
            && state["pending"] == false
        {
            if state["human"] != w.human || !state["sample_48k"].is_number() {
                self.error = Some("主持状态已变化，请核对画面及声音");
            }
            self.waiting = None;
        } else if w.started.elapsed() > Duration::from_secs(5) {
            self.waiting = None;
            self.error = Some("交接确认超时，请检查节目输出");
        }
    }
    fn sync_review(&mut self, s: &Value) {
        let cue = &s["cue"];
        if let (Some(rev), Some(generation), Some(draft)) =
            (gate(s), cue["generation"].as_u64(), cue["draft"].as_str())
            && self.waiting.is_none()
            && present(s)
            && cue["state"] == "awaiting_review"
            && cue["guide"].is_null()
        {
            if !matches!(&self.review,Some((r,g,_)) if *r==rev && *g==generation) {
                self.review = Some((rev, generation, draft.into()));
            }
        } else {
            self.review = None;
        }
    }
    pub(in crate::production) fn dispatch(&mut self, run: &Run, s: &Value, mut command: Value) {
        let Some(rev) = gate(s) else {
            return;
        };
        if self.waiting.is_some() {
            return;
        }
        if matches!(
            command["command"].as_str(),
            Some("ask" | "speak" | "review" | "material_question" | "take_material_draft")
        ) && !present(s)
        {
            return;
        }
        if matches!(
            command["command"].as_str(),
            Some("ask" | "speak" | "script")
        ) {
            let Ok(key) = nonce() else {
                self.error = Some("未生成请求编号，请重试");
                return;
            };
            command["request_id"] = json!(key);
        }
        self.voice.cancel();
        self.clear_memory = None;
        command["host_revision"] = json!(rev);
        self.error = None;
        run.send(command);
    }
    fn voice_route(&self, review_required: bool) -> Option<dictation::Route> {
        (self.voice_allowed
            && self.waiting.is_none()
            && self.question.is_empty()
            && self.model.can_ask())
        .then(|| dictation::Route {
            model: self.model.name().to_owned(),
            audience: self.independent_question,
            review: review_required || self.independent_question,
        })
    }
    fn deliver_transcript(&mut self, run: &Run, s: &Value, review_required: bool) {
        let route = self.voice_route(review_required);
        if let Some(cmd) = self.voice.submission(s, route) {
            self.dispatch(run, s, cmd);
        }
    }
    fn answer_request(&self) -> Value {
        json!({"command":"ask","model":self.model.name(),"question":self.question.trim(),
            "audience":self.independent_question})
    }
    fn memory_controls(&mut self, ui: &mut egui::Ui, run: &Run, s: &Value) {
        let memory = &s["dialogue_memory"];
        let (Some(revision), Some(turns), Some(handoff)) = (
            memory["revision"].as_u64(),
            memory["turns"].as_u64(),
            gate(s),
        ) else {
            self.clear_memory = None;
            return;
        };
        let key = (handoff, revision);
        let enabled = turns > 0 && memory["busy"] == false;
        if !enabled || self.clear_memory != Some(key) {
            self.clear_memory = None;
        }
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!("连续问答记忆 · {turns}/6 轮"));
            if self.clear_memory.is_some() {
                ui.label("后续问题将不再引用之前的对话。录像和场次记录保留。");
                if ui.button("确认清空").clicked() {
                    self.dispatch(
                        run,
                        s,
                        json!({"command":"clear_dialogue","expected":revision}),
                    );
                }
                if ui.button("取消清空").clicked() {
                    self.clear_memory = None;
                }
            } else if ui
                .add_enabled(enabled, egui::Button::new("清空对话记忆"))
                .clicked()
            {
                self.clear_memory = Some(key);
            }
        });
    }
    pub(in crate::production) fn show(
        &mut self,
        ui: &mut egui::Ui,
        run: &Run,
        s: &Value,
        review_required: bool,
        chat: &crate::production::chat::Desk,
    ) {
        self.poll(s);
        self.sync_review(s);
        ui.group(|ui| self.controls(ui, run, s, review_required, chat));
    }
    fn controls(
        &mut self,
        ui: &mut egui::Ui,
        run: &Run,
        s: &Value,
        review_required: bool,
        chat: &crate::production::chat::Desk,
    ) {
        let state = &s["handoff"];
        let human = state["human"] == true;
        let waiting = self.waiting.is_some() || state["pending"] == true;
        let covered = s["standby"]["active"] != false || s["standby"]["pending"] != false;
        let name = s["host"]["name"].as_str().unwrap_or("主持人");
        ui.horizontal_wrapped(|ui| {
            ui.strong(name);
            if waiting {
                ui.spinner();
                ui.label("等待节目确认交接…");
            } else if covered {
                ui.label("静音备用中，主持控制已暂停");
            } else {
                let label = if human {
                    "交还角色"
                } else {
                    "真人接管  F7"
                };
                if ui
                    .button(label)
                    .on_hover_text(
                        "接管会取消临时播报与模型回答并暂停节目单。不会启用麦克风或改变路由。",
                    )
                    .clicked()
                {
                    self.change(run, s, !human);
                }
                if human {
                    ui.strong("真人已接管");
                } else if ui.button("打断并暂停").clicked() {
                    self.dispatch(run, s, json!({"command":"interrupt"}));
                }
                if let Some(n) = state["sample_48k"].as_u64() {
                    ui.weak(format!("最近交接 {:.2} 秒", n as f64 / 48000.));
                }
            }
        });
        if let Some(e) = self.error {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
        if waiting || self.waiting.is_some() || gate(s).is_none() || !present(s) {
            self.guided = Default::default();
        }
        if let Some((summary, slow)) = interruption_summary(&s["interruptions"]) {
            let colour = if slow {
                ui.visuals().warn_fg_color
            } else {
                ui.visuals().weak_text_color()
            };
            ui.colored_label(colour,summary).on_hover_text("统计本场最近最多 30 次有声打断，从媒体进程收到请求到提交停声帧。无声取消和平台播放缓冲不计入，P95 目标为 250 ms 以内。");
        }
        if human || waiting || self.waiting.is_some() {
            ui.label(super::microphone(&s["mix"]));
            if let Some(ms) = s["rundown"]["position_ms"].as_u64() {
                ui.weak(format!("节目单暂停于本段 {:.1} 秒", ms as f64 / 1000.));
            }
            if human
                && !waiting
                && self.waiting.is_none()
                && !covered
                && s["source"] == "publishing"
                && present(s)
                && let Some(expected) = state["revision"].as_u64()
                && let Some(target) = crate::programme::handback::controls(ui, &s["rundown"])
            {
                if target.play {
                    self.change_to(run, s, false, Some(target));
                } else if !run.try_command(target.command(expected)) {
                    self.error = Some("暂时无法预备段落，请检查播出连接。");
                } else {
                    self.error = None;
                }
            }
            return;
        }
        if gate(s).is_none() {
            return;
        }
        if !present(s) {
            ui.weak("等待主持形象进入播出画面。角色不可见或渲染中断时暂停播报。");
            return;
        }
        if let Some(command) = script_controls(ui, s) {
            self.dispatch(run, s, command);
        }
        let timing = &s["dictation_timing"];
        if let (Some(gen_id), Some(asr), Some(onset)) = (
            timing["generation"].as_u64(),
            timing["transcription_ms"].as_u64(),
            timing["onset_ms"].as_u64(),
        ) {
            let reviewed = timing["reviewed"] == true;
            ui.weak(format!(
                "松键提问 #{gen_id} · 转写 {asr} ms · 节目首音 {onset} ms{}",
                if reviewed {
                    "（含人工审核）"
                } else {
                    ""
                }
            ));
            if let (Some(send), Some(generate), Some(synth), Some(play)) = (
                timing["delivery_ms"].as_u64(),
                timing["first_clause_ms"].as_u64(),
                timing["synthesis_ms"].as_u64(),
                timing["playback_ms"].as_u64(),
            ) {
                let label = if reviewed {
                    "生成与审核"
                } else {
                    "首句生成"
                };
                ui.weak(format!(
                    "传递 {send} ms · {label} {generate} ms · 合成 {synth} ms · 等待播出 {play} ms"
                ));
            }
            if let (Some(n), Some(p50), Some(p95)) = (
                timing["direct_turns"].as_u64(),
                timing["p50_ms"].as_u64(),
                timing["p95_ms"].as_u64(),
            ) {
                let sample_note = if n < 30 { " · 不足 30 轮" } else { "" };
                ui.weak(format!("最近 {n} 次直接播出 · 首音 P50 {p50} ms · P95 {p95} ms{sample_note}"))
                    .on_hover_text("本场同一模型最近最多 30 次松键提问到本地角色首音，不含人工审批、未出声的轮次或平台播放延迟。");
            }
        }
        let cue = &s["cue"];
        if let Some(phase) = cue["state"].as_str() {
            if phase == "cancelled" && cue["silenced"] == false {
                ui.label("已收到打断请求，等待本机停声");
            } else if let Some(label) =
                crate::production::chat::Desk::selection_label(&cue["comment"])
            {
                ui.strong(format!("{label} · {}", cue_state(phase)));
            } else {
                ui.label(cue_state(phase));
            }
            if phase == "cancelled"
                && cue["silenced"] == true
                && let Some(us) = cue["stop_us"].as_u64()
            {
                let kind = if cue["had_audio"] == true {
                    "上一段角色语音已停"
                } else {
                    "取消时上一帧无角色声音"
                };
                ui.weak(format!(
                    "{kind} · 本机处理 {:.1} ms，不含平台缓冲",
                    us as f64 / 1000.
                ));
            }
            if let Some(e) = cue["error"].as_str() {
                ui.colored_label(ui.visuals().warn_fg_color, e);
            }
            if phase == "speaking"
                && let Some(t) = cue["utterance"].as_str()
            {
                ui.label(t);
            }
            if let Some(refs) = cue["material_refs"].as_array()
                && !refs.is_empty()
            {
                ui.weak(format!(
                    "引用资料 {}",
                    refs.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("、")
                ));
            }
        }
        let (guided, cmd) = self.guided.show(
            ui,
            chat,
            s,
            self.model.name(),
            !self.voice.monitoring_pause(),
        );
        if guided {
            self.voice.close();
            if let Some(cmd) = cmd {
                self.dispatch(run, s, cmd);
            }
            return;
        }
        if let Some((_, generation, text)) = &mut self.review {
            ui.strong(if cue["draft_recovery"] == "model_error" {
                "模型未能生成回答 · 请人工拟答或丢弃"
            } else if cue["draft_recovery"] == "operator" {
                "已停止生成 · 请人工拟答或丢弃"
            } else if cue["manual"] == true {
                "人工拟答 · 不调用模型"
            } else {
                "回答草稿 · 核对后再播"
            });
            let remaining = cue["review_remaining_ms"].as_u64();
            if let Some(ms) = remaining {
                let label = format!("审核剩余 {} 秒，超时后本次回答将取消。", ms.div_ceil(1000));
                if ms <= 10000 {
                    ui.colored_label(ui.visuals().warn_fg_color, label);
                } else {
                    ui.weak(label);
                }
            }
            let reviewable = chat.answer_editor(ui, s, text) && remaining != Some(0);
            if !reviewable {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    if remaining == Some(0) {
                        "本轮审核时间已到。"
                    } else {
                        "评论已失效或来源断开，禁止批准这条回答。"
                    },
                );
            } else if !cue["comment"].is_null() {
                ui.weak("批准后将向节目中的所有观众播报，也可能进入录像。");
            }
            ui.add(
                egui::TextEdit::multiline(text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(3)
                    .char_limit(2000),
            );
            let mut action = None;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        reviewable && !text.trim().is_empty(),
                        egui::Button::new("批准并播报"),
                    )
                    .clicked()
                {
                    action = Some(
                        json!({"command":"review","generation":generation,"text":text.trim()}),
                    );
                }
                if ui.button("丢弃回答").clicked() {
                    action = Some(json!({"command":"review","generation":generation,"text":null}));
                }
            });
            if let Some(cmd) = action {
                self.dispatch(run, s, cmd);
            }
            return;
        }
        chat.quick_lines(ui, &mut self.line);
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.line)
                    .char_limit(2000)
                    .hint_text("手动插播内容"),
            );
            if ui
                .add_enabled(!self.line.trim().is_empty(), egui::Button::new("直接播报"))
                .clicked()
            {
                self.dispatch(run, s, json!({"command":"speak","text":self.line.trim()}));
            }
        });
        let expanded = ui.collapsing("本机模型问答", |ui| {
            self.memory_controls(ui, run, s);
            ui.checkbox(&mut self.independent_question, "单独回答观众问题");
            let review = review_required || self.independent_question;
            ui.weak(if self.independent_question {
                "本次提问单独处理，不读取或写入连续问答记忆。回答须经人工审核。"
            } else if review {
                "本机模型会参考本场最近的连续问答，回答须经人工审核。"
            } else {
                "本机模型会参考本场最近的连续问答，回答将直接分句播出。"
            });
            self.model.show(ui);
            if self.voice_allowed && self.waiting.is_none() {
                self.voice.mode(ui, self.voice_route(review_required));
                self.voice.show(
                    ui,
                    s,
                    &mut self.question,
                    Some(crate::production::worker::QuestionChannel::Studio(run)),
                );
            }
            ui.add(
                egui::TextEdit::multiline(&mut self.question)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .char_limit(800)
                    .hint_text("输入问题"),
            );
            let available = !self.independent_question || s["dialogue_memory"]["busy"] == false;
            let send = available && self.model.can_ask() && !self.question.trim().is_empty();
            if ui
                .add_enabled(
                    send,
                    egui::Button::new(if review {
                        "生成待审回答"
                    } else {
                        "生成并播报"
                    }),
                )
                .clicked()
            {
                self.dispatch(run, s, self.answer_request());
            }
        });
        // egui still returns a body while animating a collapse. A release
        // arriving in the same frame as the close must not send a question.
        if expanded.fully_open()
            && !expanded.header_response.clicked()
            && ui.is_enabled()
            && ui.input(|i| i.focused)
        {
            self.deliver_transcript(run, s, review_required);
        } else {
            self.clear_memory = None;
            self.voice.close();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interruption_summary_uses_microseconds_and_rejects_missing_or_inconsistent_counts() {
        assert!(interruption_summary(&Value::Null).is_none());
        for bad in [0, 31] {
            assert!(
                interruption_summary(&json!({"audible":bad,"p50_us":10,"p95_us":20})).is_none()
            );
        }
        let mut stats = json!({"audible":19,"p50_us":25500,"p95_us":250000});
        let (label, slow) = interruption_summary(&stats).unwrap();
        assert!(label.contains("25.5 ms") && label.contains("不足 20 次") && !slow);
        stats["audible"] = 30.into();
        stats["p95_us"] = 250001.into();
        let (label, slow) = interruption_summary(&stats).unwrap();
        assert!(slow && !label.contains("不足"));
        stats["p95_us"] = 500.into();
        assert!(interruption_summary(&stats).is_none());
    }

    #[test]
    fn independent_question_mode_and_confirmation_do_not_leak_to_another_show() {
        let mut live = Live {
            independent_question: true,
            clear_memory: Some((4, 8)),
            question: " 问题 ".into(),
            ..Default::default()
        };
        let cmd = live.answer_request();
        assert_eq!(cmd["audience"], true);
        assert_eq!(cmd["question"], "问题");
        live.new_session();
        assert_eq!(live.answer_request()["audience"], false);
        assert!(live.question.is_empty() && live.clear_memory.is_none());
    }
    #[test]
    fn human_control_standby_and_a_new_turn_invalidate_the_previous_approval() {
        let mut live = Live::default();
        let mut s = json!({"source":"publishing","scene":{"renderer_pid":15,"host_present":true,"pending":false},
            "handoff":{"human":false,"pending":false,"revision":2},"standby":{"active":false,"pending":false},
            "cue":{"generation":11,"state":"awaiting_review","draft":"甲"}});
        live.sync_review(&s);
        live.review.as_mut().unwrap().2 = "本地修改".into();
        live.sync_review(&s);
        assert_eq!(live.review.as_ref().unwrap().2, "本地修改");
        s["cue"]["generation"] = json!(12);
        s["cue"]["draft"] = json!("乙");
        live.sync_review(&s);
        assert_eq!(live.review.as_ref().unwrap().2, "乙");
        for (group, field) in [
            ("handoff", "human"),
            ("handoff", "pending"),
            ("standby", "active"),
            ("standby", "pending"),
            ("scene", "pending"),
        ] {
            live.sync_review(&s);
            assert!(live.review.is_some());
            s[group][field] = json!(true);
            live.sync_review(&s);
            assert!(live.review.is_none());
            s[group][field] = json!(false);
        }
        s["cue"]["state"] = json!("cancelled");
        live.sync_review(&s);
        assert!(live.review.is_none());
    }
}

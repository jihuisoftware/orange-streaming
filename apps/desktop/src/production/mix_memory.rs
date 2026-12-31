//! Compare the acknowledged on-air mixer with an in-session memory. No
//! preview edits, input identifiers or credentials enter a memory command.
pub(crate) mod take;
use eframe::egui;
use orange_program::mix::{
    Channels, Compressor, DuckTarget, DuckTrigger, Fader, Levels,
    memory::{Action, Edit, Slot, Status},
};
use serde_json::Value;

#[derive(Default)]
pub(crate) struct Panel {
    review: Option<(String, Edit, Levels, Levels)>,
}

fn sends(c: Channels) -> String {
    let mut names = vec![];
    for (name, on) in [
        ("节目", c.programme),
        ("角色", c.presenter),
        ("麦克风", c.microphone),
        ("系统", c.system),
    ] {
        if on {
            names.push(name);
        }
    }
    if names.is_empty() {
        "无".to_owned()
    } else {
        names.join("、")
    }
}

fn gain(f: Fader) -> String {
    format!("{}%{}", f.percent, if f.muted { " 静音" } else { "" })
}

fn compressor(c: Option<Compressor>) -> String {
    c.map_or_else(
        || "关".into(),
        |v| {
            format!(
                "{} dB · {}∶1 · {} / {} ms",
                v.threshold_db, v.ratio, v.attack_ms, v.release_ms
            )
        },
    )
}

fn equalizer(eq: Option<orange_program::mix::SpeechEq>) -> String {
    eq.map_or_else(
        || "关".into(),
        |v| {
            format!(
                "低 {:+} / 中 {:+} / 高 {:+} dB",
                v.low_db, v.mid_db, v.high_db
            )
        },
    )
}

fn duck(l: Levels) -> String {
    if !l.duck_background {
        return "关".into();
    }
    let d = l.ducking;
    let by = match d.trigger {
        DuckTrigger::Microphone => "麦克风",
        DuckTrigger::Presenter => "角色",
        DuckTrigger::Either => "麦克风或角色",
    };
    let target = match d.target {
        DuckTarget::Media => "素材",
        DuckTarget::System => "系统",
        DuckTarget::Both => "素材和系统",
    };
    format!(
        "{by}压低{target} · {} dB · {}% · {} / {} / {} ms",
        d.threshold_db, d.floor_percent, d.attack_ms, d.hold_ms, d.release_ms
    )
}

fn details(ui: &mut egui::Ui, current: Levels, target: Levels) {
    let db = |d: Option<i8>| d.map_or_else(|| "关".into(), |v| format!("{v} dB"));
    let delay = |l: Levels| {
        let f = l.effects;
        format!(
            "{} / {} / {} / {} / {} ms",
            f.media_ms, f.presenter_ms, f.mic_ms, f.system_ms, f.test_video_ms
        )
    };
    let (a, b) = (current.effects, target.effects);
    for (label, old, new, always) in [
        (
            "推流发送",
            sends(current.routes.stream),
            sends(target.routes.stream),
            true,
        ),
        (
            "录像发送",
            sends(current.routes.recording),
            sends(target.routes.recording),
            true,
        ),
        (
            "监听发送",
            sends(current.routes.monitor),
            sends(target.routes.monitor),
            true,
        ),
        (
            "节目",
            gain(current.programme),
            gain(target.programme),
            true,
        ),
        (
            "角色",
            gain(current.presenter),
            gain(target.presenter),
            true,
        ),
        (
            "麦克风",
            gain(current.microphone),
            gain(target.microphone),
            true,
        ),
        ("系统", gain(current.system), gain(target.system), true),
        (
            "延迟（素材 / 角色 / 麦克风 / 系统 / 测试画面）",
            delay(current),
            delay(target),
            false,
        ),
        (
            "麦克风降噪",
            db(a.noise_floor_db),
            db(b.noise_floor_db),
            false,
        ),
        ("限幅", db(a.ceiling_db), db(b.ceiling_db), false),
        (
            "麦克风压缩",
            compressor(a.mic_compressor),
            compressor(b.mic_compressor),
            false,
        ),
        (
            "角色压缩",
            compressor(a.presenter_compressor),
            compressor(b.presenter_compressor),
            false,
        ),
        (
            "麦克风均衡",
            equalizer(a.mic_eq),
            equalizer(b.mic_eq),
            false,
        ),
        (
            "角色均衡",
            equalizer(a.presenter_eq),
            equalizer(b.presenter_eq),
            false,
        ),
        ("讲话压低", duck(current), duck(target), false),
    ] {
        if old != new {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{label} · {old} → {new}"),
            );
        } else if always {
            ui.weak(format!("{label} · {new}"));
        }
    }
}

fn fade_controls(ui: &mut egui::Ui, edit: &mut Edit, transition_ms: u16) {
    ui.horizontal_wrapped(|ui| {
        ui.label("推子渐变");
        ui.selectable_value(&mut edit.fade_ms, 0, "立即调用");
        for ms in [500, 1000, 2000] {
            ui.selectable_value(&mut edit.fade_ms, ms, format!("渐变 {ms} ms"));
        }
        if transition_ms >= 100 {
            ui.selectable_value(&mut edit.fade_ms, transition_ms, "与转场等长");
        }
        if edit.fade_ms > 0 {
            ui.add(
                egui::DragValue::new(&mut edit.fade_ms)
                    .range(100..=orange_program::mix::memory::MAX_FADE_MS)
                    .suffix(" ms"),
            );
        }
    });
    if edit.fade_ms > 0 {
        ui.weak("推子从当前音量逐步变化，新开启的发送从零淡入。关闭发送、静音、零音量和处理设置立即生效。");
    }
}

fn confirmation(
    ui: &mut egui::Ui,
    edit: Edit,
    current: Levels,
    target: Levels,
    locks: orange_program::mix::input_mute::Locks,
) -> String {
    let slot = edit.slot;
    match edit.action {
        Action::Store => {
            ui.strong(format!("覆盖混音 {slot:?}？原记忆将被替换。"));
            format!("确认覆盖 {slot:?}")
        }
        Action::Clear => {
            ui.strong(format!("清除混音 {slot:?}？当前输出保持不变。"));
            format!("确认清除 {slot:?}")
        }
        Action::Recall => {
            ui.strong(format!("当前混音 → 混音 {slot:?}"));
            details(ui, current, target);
            ui.label("调用可能让已静音或仅录制的声音进入直播。请核对发送和处理参数。");
            for (name, locked) in [
                ("全场", current.mute_all),
                ("麦克风", locks.microphone),
                ("系统声", locks.system),
            ] {
                if locked {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("{name}仍锁定静音，解除前请核对新路由。"),
                    );
                }
            }
            format!("确认调用 {slot:?}")
        }
    }
}

fn read(mix: &Value) -> Option<(Status, Levels, orange_program::mix::input_mute::Status, u64)> {
    let memory: Status = serde_json::from_value(mix.get("memory")?.clone()).ok()?;
    let levels: Levels = serde_json::from_value(mix["levels"].clone()).ok()?;
    let locks = super::input_mute::status(mix)?;
    let version = mix["version"].as_u64()?;
    levels.valid().then_some((memory, levels, locks, version))
}

impl Panel {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: &str,
        mix: &Value,
        gate: Option<u64>,
        enabled: bool,
    ) -> Option<Edit> {
        let Some((memory, levels, locks, version)) = read(mix) else {
            self.review = None;
            return None;
        };
        let ready = enabled
            && memory.ready
            && gate.is_some()
            && !locks.pending
            && mix["applied_version"] == version;
        let supports_fade = mix["memory_fade_version"] == 1;
        let review = |action: Action, slot: Slot, fade_ms: u16| {
            if !ready {
                return None;
            }
            let saved = memory.stored(slot, levels.mute_all);
            let target = match action {
                Action::Recall => saved.filter(|v| *v != levels)?,
                Action::Clear => saved?,
                Action::Store => levels,
            };
            let edit = Edit {
                fade_ms,
                action,
                slot,
                revision: memory.revision,
                mix: version,
                gate: gate?,
                locks: locks.revision(),
            };
            (edit.valid() && (fade_ms == 0 || supports_fade))
                .then(|| (session.to_owned(), edit, levels, target))
        };
        let expired = self.review.as_ref().is_some_and(|(_, edit, _, _)| {
            review(edit.action, edit.slot, edit.fade_ms) != self.review
        });
        if expired {
            self.review = None;
        }
        let mut submit = None;
        let applied = mix["applied_version"] == version;
        let body = egui::CollapsingHeader::new("本场混音记忆")
            .id_salt(("mix-memory", session))
            .show(ui, |ui| {
                ui.weak("保存已生效的本场混音。音频设备更换、重连或场次结束时清空两组记忆。");
                let fading = &mix["memory_fade"];
                if let (Some(slot), Some(ms)) =
                    (fading["slot"].as_str(), fading["remaining_ms"].as_u64())
                {
                    ui.label(format!("正在调用混音 {slot} · 推子渐变剩余 {ms} ms"));
                    ui.weak("推子显示目标音量，实际输出请看电平。直接应用新混音将结束渐变。");
                } else if !applied {
                    ui.weak("等待本场混音生效…");
                } else if !ready {
                    ui.weak("请先应用或撤销调整，结束提问或限时解锁，等待主节目和音频输入稳定。");
                }
                if expired {
                    ui.weak("混音状态已变化，请重新核对。");
                }
                if let Some((_, mut edit, current, target)) = self.review.clone() {
                    let label = confirmation(ui, edit, current, target, locks.locks());
                    if supports_fade && edit.action == Action::Recall {
                        fade_controls(ui, &mut edit, 0);
                        if let Some(review) = self.review.as_mut() {
                            review.1 = edit;
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(label).clicked() {
                            submit = Some(edit);
                            self.review = None;
                        }
                        if ui.button("放弃本次操作").clicked() {
                            self.review = None;
                        }
                    });
                    return;
                }
                for slot in [Slot::A, Slot::B] {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(saved) = memory.stored(slot, levels.mute_all) {
                            let same = saved == levels;
                            let suffix = if same && applied && fading.is_null() {
                                " · 当前"
                            } else {
                                ""
                            };
                            ui.strong(format!("混音 {slot:?}{suffix}"));
                            for (action, label, allow) in [
                                (Action::Recall, "调用", !same),
                                (Action::Store, "覆盖", !same),
                                (Action::Clear, "清除", true),
                            ] {
                                let button = egui::Button::new(format!("{label} {slot:?}…"));
                                if ui.add_enabled(ready && allow, button).clicked() {
                                    self.review = review(action, slot, 0);
                                }
                            }
                        } else {
                            let save = egui::Button::new(format!("保存到混音 {slot:?}"));
                            if ui.add_enabled(ready, save).clicked() {
                                submit = review(Action::Store, slot, 0).map(|(_, edit, _, _)| edit);
                            }
                        }
                    });
                }
            });
        if body.body_returned.is_none() || body.header_response.clicked() {
            self.review = None;
        }
        submit
    }
}

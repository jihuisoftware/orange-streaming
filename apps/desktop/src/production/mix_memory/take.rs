//! A linked take is a single reviewed command. The ordinary take and its
//! shortcut never inherit a mix choice.
use super::*;
use crate::production::preload::Take;
use orange_program::scene::transition::Transition;

pub(crate) struct Controls {
    pub manual: bool,
    pub supported: bool,
    pub label: &'static str,
    pub allow_key: bool,
    pub allow_mix: bool,
}

pub(crate) struct Decision {
    pub command: Option<Value>,
    pub occupied: bool,
}

pub(crate) fn status(ui: &mut egui::Ui, scene: &Value) {
    if scene["mix_take"]["failed"] == true {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "混音、输入或备用状态已改变，未执行联动切场。请重新预载并核对混音。",
        );
    } else if scene["take_failed"] == true {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "切场前来源已失效，保留原场景。请检查预览和设备后重试。",
        );
    }
    if let Some(slot) = scene["mix_take"]["slot"].as_str()
        && let Some(at) = scene["mix_take"]["start_sample_48k"].as_u64()
    {
        ui.weak(format!(
            "本场景切入时调用混音 {slot} · 节目 {:.3} 秒",
            at as f64 / 48000.
        ));
    }
}

#[derive(PartialEq)]
struct Review {
    session: String,
    preload: String,
    scene_version: u64,
    transition: Transition,
    edit: Edit,
    current: Levels,
    target: Levels,
}

#[derive(Default)]
pub(crate) struct Panel {
    review: Option<Review>,
}

impl Panel {
    pub(crate) fn reviewing(&self) -> bool {
        self.review.is_some()
    }

    pub(crate) fn controls(
        &mut self,
        ui: &mut egui::Ui,
        state: &Value,
        draft: &orange_program::scene::Scene,
        take: &Take,
        transitions: &mut crate::relay::transitions::Panel,
        options: Controls,
    ) -> Decision {
        let standby = &state["standby"];
        let was_reviewing = self.reviewing();
        let recall = if options.manual
            && options.allow_mix
            && state["source"] == "publishing"
            && standby["active"] == false
            && standby["pending"] == false
            && standby["fallback"] != true
            && let Some(gate) = standby["revision"].as_u64()
            && let Take::Loaded(id) = take
        {
            self.show(ui, state, id, &draft.name, transitions.selected(), gate)
        } else {
            self.review = None;
            None
        };
        // A cancel, expired review or confirmation consumes this frame's
        // shortcut too. Never fall back to an unlinked cut.
        let occupied = was_reviewing || self.reviewing();
        let clicked = ui
            .horizontal_wrapped(|ui| {
                transitions.controls(
                    ui,
                    &draft.name,
                    options.manual && !occupied,
                    options.supported,
                    options.label,
                    options.allow_key,
                )
            })
            .inner;
        let command = clicked.or_else(|| recall.map(|_| transitions.selected())).map(|transition| {
            let mut cmd = serde_json::json!({"command":"take_scene","expected":state["scene"]["version"],
                "scene":draft,"captures":draft.bindings(),"transition":transition});
            if let Take::Loaded(id) = take {
                cmd["preload"] = serde_json::json!(id);
                if let Some(edit) = recall {
                    cmd["mix_recall"] = serde_json::json!(edit);
                }
            }
            cmd
        });
        Decision { command, occupied }
    }

    fn show(
        &mut self,
        ui: &mut egui::Ui,
        state: &Value,
        preload: &str,
        name: &str,
        transition: Transition,
        gate: u64,
    ) -> Option<Edit> {
        let mix = &state["mix"];
        let previous = self.review.take();
        let (memory, current, locks, version) = read(mix)?;
        let scene = &state["scene"];
        if !scene["mix_take"].is_object()
            || !memory.ready
            || locks.pending
            || mix["applied_version"] != version
        {
            return None;
        }
        let review = |slot| {
            let target = memory
                .stored(slot, current.mute_all)
                .filter(|v| *v != current)?;
            Some(Review {
                session: state["session_id"].as_str()?.into(),
                preload: preload.into(),
                scene_version: scene["version"].as_u64()?,
                transition,
                edit: Edit {
                    action: Action::Recall,
                    slot,
                    revision: memory.revision,
                    mix: version,
                    gate,
                    locks: locks.revision(),
                },
                current,
                target,
            })
        };
        if let Some(last) = previous {
            let slot = last.edit.slot;
            if review(slot).as_ref() != Some(&last) {
                ui.weak("场景或混音已变化，请重新核对。");
                return None;
            }
            ui.strong(format!(
                "切到 {name} · {} · {} ms",
                transition.effect.description(),
                transition.duration_ms
            ));
            ui.label("混音从转场第一帧起生效，转场中的前后两个场景都使用新路由。");
            confirmation(ui, last.edit, current, last.target, locks.locks());
            if ui.button(format!("确认切场并调用 {slot:?}")).clicked() {
                return Some(last.edit);
            }
            if !ui.button("取消联动").clicked() && !ui.input(|i| i.key_pressed(egui::Key::Escape))
            {
                self.review = Some(last);
            }
        } else if memory.slots.iter().flatten().any(|saved| {
            let mut levels = *saved;
            levels.mute_all = current.mute_all;
            levels != current
        }) {
            ui.horizontal_wrapped(|ui| {
                for slot in [Slot::A, Slot::B] {
                    if let Some(next) = review(slot)
                        && ui.button(format!("切场并调用混音 {slot:?}…")).clicked()
                    {
                        self.review = Some(next);
                    }
                }
            });
        }
        None
    }
}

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

/// The reviewed state excludes the running audio cursor. A change in the
/// slot, routes, locks or generation requires a fresh operator decision.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Recall {
    pub edit: Edit,
    supports_fade: bool,
    current: Levels,
    target: Levels,
    locks: orange_program::mix::input_mute::Locks,
}

impl Recall {
    pub(crate) fn choices(state: &Value, gate: u64) -> [Option<Self>; 2] {
        let mix = &state["mix"];
        let Some((memory, current, locks, version)) = read(mix) else {
            return [None; 2];
        };
        if !state["scene"]["mix_take"].is_object()
            || !memory.ready
            || locks.pending
            || mix["applied_version"] != version
            || state["standby"]["fallback"] == true
        {
            return [None; 2];
        }
        [Slot::A, Slot::B].map(|slot| {
            let target = memory
                .stored(slot, current.mute_all)
                .filter(|v| *v != current)?;
            Some(Self {
                supports_fade: mix["memory_fade_version"] == 1,
                edit: Edit {
                    fade_ms: 0,
                    action: Action::Recall,
                    slot,
                    revision: memory.revision,
                    mix: version,
                    gate,
                    locks: locks.revision(),
                },
                current,
                target,
                locks: locks.locks(),
            })
        })
    }

    pub(crate) fn with_duration(mut self, ms: u16) -> Option<Self> {
        self.edit.fade_ms = ms;
        (self.edit.valid() && (ms == 0 || self.supports_fade)).then_some(self)
    }

    pub(crate) fn compare(&mut self, ui: &mut egui::Ui, transition: Transition) {
        ui.label("混音从转场第一帧起生效，转场中的前后两个场景都使用新路由。");
        confirmation(ui, self.edit, self.current, self.target, self.locks);
        if self.supports_fade {
            fade_controls(ui, &mut self.edit, transition.duration_ms);
        }
    }
}

#[derive(PartialEq)]
struct Review {
    session: String,
    preload: String,
    scene_version: u64,
    transition: Transition,
    recall: Recall,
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
        let previous = self.review.take();
        let choices = Recall::choices(state, gate);
        let fade_ms = previous.as_ref().map_or(0, |r| r.recall.edit.fade_ms);
        let review = |slot: Slot| {
            Some(Review {
                session: state["session_id"].as_str()?.into(),
                preload: preload.into(),
                scene_version: state["scene"]["version"].as_u64()?,
                transition,
                recall: choices[slot.index()]?.with_duration(fade_ms)?,
            })
        };
        if let Some(mut last) = previous {
            let slot = last.recall.edit.slot;
            if review(slot).as_ref() != Some(&last) {
                ui.weak("场景或混音已变化，请重新核对。");
                return None;
            }
            ui.strong(format!(
                "切到 {name} · {} · {} ms",
                transition.effect.description(),
                transition.duration_ms
            ));
            last.recall.compare(ui, transition);
            if ui.button(format!("确认切场并调用 {slot:?}")).clicked() {
                return Some(last.recall.edit);
            }
            if !ui.button("取消联动").clicked() && !ui.input(|i| i.key_pressed(egui::Key::Escape))
            {
                self.review = Some(last);
            }
        } else if choices.iter().any(Option::is_some) {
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

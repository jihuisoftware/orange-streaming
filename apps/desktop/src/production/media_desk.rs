//! Shared live transport. The only staged media state on the desktop is a
//! proposed original-file time. The worker owns readiness and the decoder.
use crate::timecode::{position, timestamp};
use eframe::egui;
use orange_program::scene::media::{
    Playback, Transport,
    cue::{Action, Edit, Phase, Slot, Status, Target},
};
use serde_json::{Value, json};

pub(crate) enum Command {
    Transport(u64, u64, u32, Transport),
    Cue(Edit),
}
impl Command {
    pub(crate) fn message(self) -> Value {
        match self {
            Self::Transport(version, revision, layer, transport) => {
                json!({"command":"media_control","version":version,"revision":revision,"layer":layer,"transport":transport})
            }
            Self::Cue(edit) => json!({"command":"media_cue","edit":edit}),
        }
    }
}

#[derive(PartialEq, Eq)]
struct Scope {
    session: String,
    version: u64,
    gate: u64,
    media_revision: u64,
    revision: u64,
}

#[derive(Default)]
pub(crate) struct Panel {
    open: bool,
    owner: Option<Scope>,
    draft: Option<(u32, String)>,
}

fn range(p: &Playback) -> Option<std::ops::RangeInclusive<u64>> {
    let source = p.source_range()?;
    let ms = source.start.div_ceil(48)..=(source.end - 1) / 48;
    (!ms.is_empty()).then_some(ms)
}

fn propose(ui: &mut egui::Ui, p: &Playback, draft: &mut Option<(u32, String)>) -> Option<u64> {
    let ms = range(p)?;
    let now = (p.source_position() / 48).clamp(*ms.start(), *ms.end());
    if draft.as_ref().is_none_or(|d| d.0 != p.layer) {
        if ui.small_button("定位播出素材…").clicked() {
            *draft = Some((p.layer, timestamp(now)));
        }
        return None;
    }
    let (_, text) = draft.as_mut()?;
    ui.weak(format!(
        "原片时间 {} 至 {} · 准备期间继续正常播出",
        timestamp(*ms.start()),
        timestamp(*ms.end())
    ));
    let mut close = false;
    let mut result = None;
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(text)
                .desired_width(121.)
                .char_limit(16)
                .hint_text("00:00:05.000"),
        );
        let value = position(text).ok().flatten().filter(|v| ms.contains(v));
        let mut seek = value.unwrap_or(now);
        let old = seek;
        if ui.small_button("入点").clicked() {
            seek = *ms.start();
            *text = timestamp(seek);
        }
        if ui.small_button("−5 秒").clicked() {
            seek = seek.saturating_sub(5000).max(*ms.start());
        }
        if ui.small_button("+5 秒").clicked() {
            seek = seek.saturating_add(5000).min(*ms.end());
        }
        if ui.small_button("当前位置").clicked() {
            seek = now;
            *text = timestamp(now);
        }
        if ui
            .add(egui::Slider::new(&mut seek, ms).show_value(false))
            .changed()
            || seek != old
        {
            *text = timestamp(seek);
        }
        if ui
            .add_enabled(value.is_some(), egui::Button::new("准备定位"))
            .clicked()
        {
            result = value;
        }
        if ui.small_button("取消定位").clicked() {
            close = true;
        }
        if value.is_none() {
            ui.colored_label(ui.visuals().warn_fg_color, "请输入区间内的时:分:秒.毫秒");
        }
    });
    if close || result.is_some() {
        *draft = None;
    }
    result
}

fn review(ui: &mut egui::Ui, slot: Slot, revision: u64, at: u64) -> Option<Command> {
    let mut action = None;
    let remaining = slot.expires_48k.saturating_sub(at).div_ceil(48000);
    ui.strong(format!(
        "素材 #{} · 原片 {}",
        slot.target.layer,
        timestamp(slot.target.source_ms)
    ));
    if slot.phase == Phase::Queued {
        ui.label("等待播出确认");
        return None;
    }
    if slot.phase == Phase::Ready {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "确认后将改变当前素材的画面和声音，影响对应推流、录像和自动切场。",
        );
    }
    ui.horizontal_wrapped(|ui| {
        if slot.phase == Phase::Ready {
            if ui.button("确认定位并播放").clicked() {
                action = Some(Action::Play);
            }
            if ui.button("确认定位并暂停").clicked() {
                action = Some(Action::Hold);
            }
        } else {
            ui.spinner();
            ui.label("正在准备，原素材继续播出");
        }
        if ui.button("放弃已准备的定位").clicked() {
            action = Some(Action::Discard);
        }
        ui.weak(format!("剩余 {remaining} 秒"));
    });
    action.map(|action| {
        Command::Cue(Edit {
            target: slot.target,
            revision,
            action,
        })
    })
}

impl Panel {
    #[cfg(windows)]
    pub(crate) fn expanded() -> Self {
        Self {
            open: true,
            ..Self::default()
        }
    }

    fn bind(&mut self, owner: Option<Scope>) {
        if self.owner != owner {
            self.owner = owner;
            self.draft = None;
        }
    }
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        scene: &Value,
        gate: Option<u64>,
        enabled: bool,
    ) -> Option<Command> {
        let (Some(items), Some(version), Some(media_revision)) = (
            scene["media"].as_array().filter(|v| !v.is_empty()),
            scene["version"].as_u64(),
            scene["media_revision"].as_u64(),
        ) else {
            self.bind(None);
            return None;
        };
        let available = scene["pending"] == false && scene["media_pending"] == false;
        let status = serde_json::from_value::<Status>(scene["media_cue"].clone()).ok();
        let owner =
            session
                .zip(gate)
                .zip(status)
                .filter(|_| available)
                .map(|((session, gate), s)| Scope {
                    session: session.into(),
                    version,
                    gate,
                    media_revision,
                    revision: s.revision,
                });
        self.bind(owner);
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut self.open, "播出素材");
            if let Some(slot) = status.and_then(|s| s.slot) {
                ui.strong(match slot.phase {
                    Phase::Preparing => "正在准备定位",
                    Phase::Ready => "定位待确认",
                    Phase::Queued => "等待播出确认",
                });
            }
        });
        if !self.open {
            self.draft = None;
            return None;
        }
        let mut command = None;
        ui.add_enabled_ui(enabled && available, |ui| {
            let slot = status.and_then(|s| s.slot);
            if let (Some(scope), Some(s)) = (&self.owner, status) {
                if let Some(slot) = slot {
                    if slot.target.gate == scope.gate
                        && slot.target.media_revision == media_revision
                        && slot.target.version == version
                    {
                        command = ui
                            .group(|ui| {
                                review(
                                    ui,
                                    slot,
                                    s.revision,
                                    scene["media_sample"].as_u64().unwrap_or_default(),
                                )
                            })
                            .inner;
                    }
                } else if let Some(e) = s.last {
                    ui.weak(e.description());
                }
            }
            for item in items {
                let Ok(p) = serde_json::from_value::<Playback>(item.clone()) else {
                    continue;
                };
                ui.push_id(("programme-clip", version, p.layer), |ui| {
                    if let Some(op) = crate::relay::scenes::transport(ui, &p, true) {
                        command = Some(Command::Transport(version, media_revision, p.layer, op));
                        self.draft = None;
                    }
                    if slot.is_none()
                        && p.error.is_none()
                        && let Some(scope) = &self.owner
                        && scene["cue_layers"]
                            .as_array()
                            .is_some_and(|ids| ids.iter().any(|id| id == p.layer))
                        && let Some(source_ms) = propose(ui, &p, &mut self.draft)
                    {
                        let target = Target {
                            gate: scope.gate,
                            version,
                            media_revision,
                            layer: p.layer,
                            source_ms,
                        };
                        command = Some(Command::Cue(Edit {
                            target,
                            revision: scope.revision,
                            action: Action::Prepare,
                        }));
                    }
                });
            }
            if slot.is_some() {
                ui.weak("改变素材播放、音量或声音去向会取消待确认定位。");
            }
        });
        command
    }
}

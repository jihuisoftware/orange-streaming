//! A local-only capture checklist. A choice names an exact existing
//! scene/layer pair. Nothing here enumerates devices or sends a take.
use super::{Canvas, Deck, Input, Layer, Scene, capture, egui};
use orange_program::scene::{Rect, capture::Target, privacy::MAX_MASKS};
use std::collections::BTreeSet;
#[cfg(test)]
mod tests;

type Key = (u32, u32);
const CHANGED: &str = "预览来源、尺寸或草稿已变化，请关闭后重新核对。";

#[derive(Clone, PartialEq, Eq)]
struct Source {
    layer: u32,
    target: Target,
    instance: Option<u64>,
    size: [u32; 2],
    masks: Vec<Rect>,
    protect: bool,
    lock: bool,
}

impl Source {
    fn read(scene: &Scene, selected: Option<u32>, inputs: &capture::Panel) -> Option<Self> {
        let id = selected?;
        let layer = scene
            .layers
            .iter()
            .find(|l| l.id == id && l.needs_capture())?;
        let Input::Capture {
            target: Some(target),
            ..
        } = &layer.input
        else {
            return None;
        };
        let (size, instance) = inputs.verified_picture(scene, id, target)?;
        let mut protect = false;
        let mut lock = false;
        for peer in scene.layers.iter().filter(|l| l.needs_capture()) {
            if let Input::Capture {
                target: Some(other),
                standby_on_loss: true,
                ..
            } = &peer.input
                && target.same_source(other)
            {
                protect = true;
                lock |= peer.capture_size.is_some();
            }
        }
        Some(Self {
            layer: id,
            target: target.clone(),
            instance,
            size,
            masks: scene.masks_for(layer),
            protect,
            lock,
        })
    }

    fn blocked(&self, layer: &Layer) -> Option<&'static str> {
        let Input::Capture { source, target, .. } = &layer.input else {
            return Some("不是采集图层");
        };
        if target.is_some() {
            Some("已绑定")
        } else if source != &self.target.kind() {
            Some("类型不同")
        } else if layer.locked {
            Some("图层已锁定")
        } else if !layer.needs_capture() {
            Some("两个画幅均未启用")
        } else if layer.capture_size.is_some_and(|size| size != self.size) {
            Some("与锁定尺寸不符")
        } else if self
            .masks
            .iter()
            .filter(|r| !layer.masks.contains(r))
            .count()
            + layer.masks.len()
            > MAX_MASKS
        {
            Some("合并遮挡超过 8 处")
        } else {
            None
        }
    }

    fn apply(&self, deck: &Deck, selected: &BTreeSet<Key>) -> Result<Deck, &'static str> {
        if selected.is_empty() {
            return Err("请勾选需要绑定的图层。");
        }
        let mut next = deck.clone();
        for &(scene, id) in selected {
            if scene == deck.selected {
                return Err(CHANGED);
            }
            let layer = next
                .scenes
                .iter_mut()
                .find(|s| s.id == scene)
                .and_then(|s| s.layers.iter_mut().find(|l| l.id == id))
                .ok_or(CHANGED)?;
            if let Some(reason) = self.blocked(layer) {
                return Err(reason);
            }
            let Input::Capture {
                target,
                standby_on_loss,
                ..
            } = &mut layer.input
            else {
                return Err(CHANGED);
            };
            *target = Some(self.target.clone());
            *standby_on_loss |= self.protect;
            if self.lock {
                layer.capture_size = Some(self.size);
            }
            // Keep a local copy so hiding or deleting a donor cannot
            // uncover a region in a different scene.
            for rect in &self.masks {
                if !layer.masks.contains(rect) {
                    layer.masks.push(*rect);
                }
            }
        }
        next.validate()?;
        Ok(next)
    }
}

pub(super) struct Panel {
    original: Deck,
    source: Option<Source>,
    selected: BTreeSet<Key>,
    review: bool,
    expired: bool,
}
pub(super) enum Action {
    Stay,
    Close,
    Locate(Key),
    Apply(Deck),
}

fn side(layer: &Layer, c: Canvas) -> bool {
    let layout = layer.layout(c);
    layout.visible && layout.opacity > 0
}
fn details(scene: &Scene, layer: &Layer) -> String {
    let Input::Capture {
        source,
        target,
        standby_on_loss,
        ..
    } = &layer.input
    else {
        return String::new();
    };
    let view = match (
        side(layer, Canvas::Landscape),
        side(layer, Canvas::Portrait),
    ) {
        (true, true) => "横竖屏",
        (true, false) => "横屏",
        (false, true) => "竖屏",
        _ => "未启用",
    };
    let state = if target.is_some() {
        "已绑定"
    } else {
        "未绑定"
    };
    let mut info = format!(
        "{} #{} · {view} · {state}",
        capture::label(*source),
        layer.id
    );
    if layer.locked {
        info.push_str(" · 图层已锁定");
    }
    if *standby_on_loss {
        info.push_str(" · 中断保护");
    }
    if let Some([w, h]) = layer.capture_size {
        info.push_str(&format!(" · 锁定 {w} × {h}"));
    }
    let masks = scene.masks_for(layer).len();
    if masks > 0 {
        info.push_str(&format!(" · 遮挡 {masks} 处"));
    }
    if layer.video_delay_ms > 0 {
        info.push_str(&format!(" · 延迟 {} ms", layer.video_delay_ms));
    }
    info
}

pub(crate) fn inventory(ui: &mut egui::Ui, deck: &Deck) {
    for scene in &deck.scenes {
        for layer in &scene.layers {
            if matches!(layer.input, Input::Capture { .. }) {
                ui.label(format!(
                    "#{} {} · {}",
                    scene.id,
                    scene.name,
                    details(scene, layer)
                ));
            }
        }
    }
}

impl Panel {
    pub(super) fn open(deck: &Deck, id: Option<u32>, inputs: &capture::Panel) -> Self {
        Self {
            original: deck.clone(),
            source: Source::read(deck.current(), id, inputs),
            selected: BTreeSet::new(),
            review: false,
            expired: false,
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        deck: &Deck,
        id: Option<u32>,
        inputs: &capture::Panel,
    ) -> Action {
        ui.strong("本房间采集绑定");
        if ui.button("关闭绑定清单").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            return Action::Close;
        }
        self.expired |= deck != &self.original
            || (self.source.is_some() && self.source != Source::read(deck.current(), id, inputs));
        if self.expired {
            ui.colored_label(ui.visuals().warn_fg_color, CHANGED);
            return Action::Stay;
        }
        if let Some(src) = &self.source {
            let [w, h] = src.size;
            ui.label(format!(
                "沿用当前预览 · {} · {} #{} · {w} × {h}",
                deck.current().name,
                capture::label(src.target.kind()),
                src.layer
            ));
            if let Target::Camera { max_width, fps, .. } = &src.target {
                ui.weak(format!(
                    "摄像头上限 {max_width} px · {fps} fps，不绑定麦克风。"
                ));
            }
            if self.review {
                let next = match src.apply(deck, &self.selected) {
                    Ok(result) => result,
                    Err(reason) => {
                        ui.label(reason);
                        self.review = false;
                        return Action::Stay;
                    }
                };
                ui.strong(format!("核对绑定 · {} 层", self.selected.len()));
                egui::ScrollArea::vertical()
                    .max_height(220.)
                    .id_salt("capture-changes")
                    .show(ui, |ui| {
                        for scene in &next.scenes {
                            for layer in &scene.layers {
                                if self.selected.contains(&(scene.id, layer.id)) {
                                    ui.label(format!(
                                        "#{} {} · {}",
                                        scene.id,
                                        scene.name,
                                        details(scene, layer)
                                    ));
                                }
                            }
                        }
                    });
                ui.colored_label(ui.visuals().warn_fg_color,"将沿用本机来源，补齐遮挡、中断保护和尺寸锁定。每个场景内同源图层共享遮挡。请在切到直播前逐场检查画面。");
                ui.weak("只保存布局和保护设置，设备身份不写入文件。不会切场或开始推流。");
                if ui.button("确认绑定所选图层").clicked() {
                    return Action::Apply(next);
                }
                if ui.button("返回绑定选择").clicked() {
                    self.review = false;
                }
                return Action::Stay;
            }
            ui.weak("仅可勾选其他场景中同类型、已启用、未锁定且未绑定的图层。已有绑定不会被覆盖。");
        } else {
            ui.weak("先定位一个图层并在预览中选择来源。选中有画面的采集图层后，再打开清单可跨场景绑定。");
        }
        ui.weak("定位只切换预览，可能打开该场景已绑定的来源。");
        let mut action = Action::Stay;
        egui::ScrollArea::vertical()
            .id_salt("binding-list")
            .max_height(250.)
            .show(ui, |ui| {
                for scene in &deck.scenes {
                    for layer in &scene.layers {
                        if !matches!(layer.input, Input::Capture { .. }) {
                            continue;
                        }
                        let key = (scene.id, layer.id);
                        ui.push_id(key, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .small_button(format!("定位 {}-{}", key.0, key.1))
                                    .clicked()
                                {
                                    action = Action::Locate(key);
                                }
                                if let Some(src) = &self.source
                                    && scene.id != deck.selected
                                {
                                    if let Some(reason) = src.blocked(layer) {
                                        ui.weak(reason);
                                    } else {
                                        let mut selected = self.selected.contains(&key);
                                        if ui
                                            .checkbox(
                                                &mut selected,
                                                format!("绑定 {}-{}", key.0, key.1),
                                            )
                                            .changed()
                                        {
                                            if selected {
                                                self.selected.insert(key);
                                            } else {
                                                self.selected.remove(&key);
                                            }
                                        }
                                    }
                                }
                                ui.label(format!("{} · {}", scene.name, details(scene, layer)));
                            })
                        });
                    }
                }
            });
        if self.source.is_some()
            && ui
                .add_enabled(
                    !self.selected.is_empty(),
                    egui::Button::new("核对跨场景绑定…"),
                )
                .clicked()
        {
            self.review = true;
        }
        action
    }
}

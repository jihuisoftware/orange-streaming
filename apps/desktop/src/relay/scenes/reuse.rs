//! Select an ordered group from a saved scene in this editor. The selection
//! contains IDs only. No preview of a different input starts while browsing.
use super::{Canvas, Deck, Input, Layer, egui, layer_kind, music};
use orange_program::scene::{
    MAX_LAYERS,
    reuse::{Proposal, Selection},
};

#[cfg(test)]
mod tests;
pub(super) enum Action {
    Review,
    Cancel,
    Apply(Proposal),
}

fn detail(layer: &Layer) -> String {
    let mut parts = vec![];
    match &layer.input {
        Input::Image { digest, .. } | Input::Avatar { digest } => {
            parts.push(digest.chars().take(10).collect())
        }
        Input::Media { clip } => {
            parts.push(format!(
                "{} · {}",
                clip.file.format.extension(),
                clip.file.digest.chars().take(10).collect::<String>()
            ));
            if clip.subtitles.is_some() {
                parts.push("含字幕".into());
            }
        }
        Input::Text { text, .. } => parts.push(
            text.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(28)
                .collect(),
        ),
        Input::Solid { rgb: [r, g, b] } => parts.push(format!("#{r:02X}{g:02X}{b:02X}")),
        Input::Slideshow { show } => parts.push(format!("{} 张", show.slides.len())),
        Input::Timer { timer } => parts.push(
            timer
                .countdown
                .map_or_else(|| "正计时".into(), |n| format!("倒计时 {n} 秒")),
        ),
        Input::Capture {
            standby_on_loss: true,
            ..
        } => parts.push("中断保护".into()),
        _ => {}
    }
    if !music(layer) {
        let shown = |c| {
            let l = layer.layout(c);
            l.visible && l.opacity > 0
        };
        parts.push(
            match (shown(Canvas::Landscape), shown(Canvas::Portrait)) {
                (true, true) => "横竖屏",
                (true, false) => "仅横屏",
                (false, true) => "仅竖屏",
                _ => "两幅均隐藏",
            }
            .into(),
        );
    }
    if layer.locked {
        parts.push("锁定".into());
    }
    if layer.overlay {
        parts.push("净版隐藏".into());
    }
    if !layer.motion.empty() {
        parts.push("动效".into());
    }
    if !layer.masks.is_empty() {
        parts.push(format!("{} 处遮挡", layer.masks.len()));
    }
    parts.join(" · ")
}

fn row(ui: &mut egui::Ui, pick: &mut Selection, l: &Layer) {
    let mut selected = pick.layers.contains(&l.id);
    ui.horizontal_wrapped(|ui| {
        if ui
            .checkbox(&mut selected, format!("{} #{}", layer_kind(l), l.id))
            .changed()
        {
            if selected {
                pick.layers.insert(l.id);
            } else {
                pick.layers.remove(&l.id);
                pick.keep_bindings.remove(&l.id);
            }
        }
        ui.weak(detail(l));
        if selected
            && let Input::Capture {
                target: Some(t),
                source,
                ..
            } = &l.input
            && t.valid()
            && t.kind() == *source
        {
            let mut keep = pick.keep_bindings.contains(&l.id);
            if ui
                .checkbox(&mut keep, "沿用本机绑定")
                .on_hover_text(
                    "仅在本次编辑中沿用已经选定的同一采集来源。加入草稿后可能立即开始预览。",
                )
                .changed()
            {
                if keep {
                    pick.keep_bindings.insert(l.id);
                } else {
                    pick.keep_bindings.remove(&l.id);
                }
            }
        }
    });
}

// Geometry-only diagrams avoid opening another camera or decoding files
// from the source scene. Layer IDs match the proposed destination IDs.
fn diagram(ui: &mut egui::Ui, p: &Proposal, c: Canvas, scale: f32) {
    let (w, h) = c.size();
    let size = egui::vec2(w as f32, h as f32) * scale;
    let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 3., egui::Color32::from_rgb(23, 29, 40));
    for (i, l) in p.scene.layers.iter().enumerate() {
        let layout = l.layout(c);
        if music(l) || !layout.visible || layout.opacity == 0 {
            continue;
        }
        let b = layout.bounds;
        let rect = egui::Rect::from_min_size(
            area.min + area.size() * egui::vec2(b.x as f32, b.y as f32) / 1000.,
            area.size() * egui::vec2(b.w as f32, b.h as f32) / 1000.,
        );
        let current = i < p.first;
        let colour = if current {
            egui::Color32::from_gray(132)
        } else {
            egui::Color32::from_rgb(255, 175, 65)
        };
        painter.rect_filled(
            rect,
            0.,
            colour.gamma_multiply(if current { 0.05 } else { 0.12 }),
        );
        painter.rect_stroke(
            rect,
            0.,
            (if current { 1.0 } else { 1.5 }, colour),
            egui::StrokeKind::Inside,
        );
        if !current && rect.width() > 18. && rect.height() > 14. {
            painter.text(
                rect.left_top() + egui::vec2(3., 2.),
                egui::Align2::LEFT_TOP,
                format!("#{}", l.id),
                egui::FontId::monospace(11.),
                colour,
            );
        }
    }
}

fn summary(ui: &mut egui::Ui, p: &Proposal, pick: &Selection) {
    let added = &p.scene.layers[p.first..];
    let ids = added
        .iter()
        .map(|l| format!("#{}", l.id))
        .collect::<Vec<_>>()
        .join("、");
    ui.strong(format!(
        "新增 {ids} · 加入后 {} / {MAX_LAYERS} 层",
        p.scene.layers.len()
    ));
    if added.iter().any(|l| !music(l)) {
        let scale = ((ui.available_width() - 16.) / 2000.).clamp(0.04, 0.125);
        ui.horizontal(|ui| {
            diagram(ui, p, Canvas::Landscape, scale);
            diagram(ui, p, Canvas::Portrait, scale);
        });
        ui.weak("横屏与竖屏起点布局 · 灰色为已有图层，橙色为新增图层。仅示意位置，不加载来源。");
    }
    if p.unbound > 0 {
        ui.label(format!(
            "{} 个采集图层未沿用绑定，需在目标场景中重新选择来源。",
            p.unbound
        ));
    }
    if !pick.keep_bindings.is_empty() {
        ui.label(format!(
            "沿用 {} 个本机绑定，绑定不会写入场景包。",
            pick.keep_bindings.len()
        ));
    }
    if p.shared_audio > 0 {
        ui.weak("相同文件的同一片段在每路混音中只计一次。不同起止点会分别混音。");
    }
    if p.carried_masks > 0 {
        ui.label(format!(
            "同时保存 {} 处原来由其他图层提供的遮挡。",
            p.carried_masks
        ));
    }
    if p.extended_slides > 0 {
        let extended = p.extended_slides;
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("{extended} 个轮播会把部分图片继承的遮挡扩展到所有图片。可同时勾选提供遮挡的图层，以保留逐页范围。"),
        );
    }
    if p.affected_peers > 0 {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!(
                "目标场景中有 {} 个已有图层将共享新增遮挡。请逐层核对。",
                p.affected_peers
            ),
        );
    }
    if added
        .iter()
        .any(|l| matches!(l.input, Input::Avatar { .. }))
    {
        ui.weak("形象沿用原版本。请在开播前检查角色是否匹配。");
    }
}

pub(super) fn show(ui: &mut egui::Ui, deck: &Deck, pick: &mut Selection) -> Action {
    let mut action = Action::Review;
    ui.group(|ui| {
        ui.strong(format!("复用图层到「{}」", deck.current().name));
        ui.weak("按原有层级添加到当前场景顶部。位置、裁剪、效果、锁定和显隐分别保留，可一起撤销。");
        let current = |id| deck.scenes.iter().find(|s| s.id == id);
        let label = |s: &super::Scene| format!("{} · #{}", s.name, s.id);
        let mut source = pick.source;
        egui::ComboBox::from_label("来源场景")
            .selected_text(current(source).map_or_else(|| "选择来源场景".into(), label))
            .show_ui(ui, |ui| {
                for scene in &deck.scenes {
                    ui.selectable_value(&mut source, scene.id, label(scene));
                }
            });
        if source != pick.source {
            *pick = Selection {
                source,
                ..Default::default()
            };
        }
        if let Some(from) = current(source) {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("全选图层").clicked() {
                    pick.layers = from.layers.iter().map(|l| l.id).collect();
                }
                if ui.small_button("清空图层选择").clicked() {
                    pick.layers.clear();
                    pick.keep_bindings.clear();
                }
                ui.weak(format!("已选 {} 层 · 上层在前", pick.layers.len()));
            });
            if from.layers.is_empty() {
                ui.weak("来源场景还没有图层。");
            }
            egui::ScrollArea::vertical()
                .max_height(208.)
                .id_salt(("reuse-layers", source))
                .show(ui, |ui| {
                    for l in from.layers.iter().rev() {
                        ui.push_id(l.id, |ui| row(ui, pick, l));
                    }
                });
            if from.clips().any(|(id, _)| pick.layers.contains(&id)) {
                ui.checkbox(&mut pick.silence_media, "新增素材关闭推流、录像和监听声音");
                ui.weak("默认保留原有声音路由。仅隐藏画面不会静音。");
            }
        }
        let plan = pick.prepare(deck);
        match &plan {
            Ok(p) => summary(ui, p, pick),
            Err(err) => {
                ui.weak(*err);
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(plan.is_ok(), egui::Button::new("加入当前草稿"))
                .clicked()
                && let Ok(p) = plan
            {
                action = Action::Apply(p);
            }
            if ui.button("取消复用图层").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape))
            {
                action = Action::Cancel;
            }
        });
    });
    action
}

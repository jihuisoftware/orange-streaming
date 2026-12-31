use eframe::egui;
use orange_program::{
    canvas::Canvas,
    scene::{
        Layer,
        effects::{Key, Rotation, Screen, Shadow},
    },
};

pub(super) fn panel(
    ui: &mut egui::Ui,
    scene: u32,
    layer: &mut Layer,
    canvas: Canvas,
    can_pick: bool,
) -> bool {
    let mut pick = false;
    let other = match canvas {
        Canvas::Landscape => Canvas::Portrait,
        Canvas::Portrait => Canvas::Landscape,
    };
    let id = layer.id;
    let fx = &mut layer.layout_mut(canvas).effects;
    let mut copy = false;
    egui::CollapsingHeader::new("图层效果")
        .id_salt(("layer-style", scene, id))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(canvas.label());
                if ui.button("重置本画幅效果").clicked() {
                    *fx = Default::default();
                }
                copy = ui
                    .button(match other {
                        Canvas::Landscape => "复制效果到横屏",
                        Canvas::Portrait => "复制效果到竖屏",
                    })
                    .on_hover_text("覆盖另一个画幅的效果，保留原有位置、裁剪和透明度")
                    .clicked();
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("旋转");
                for (value, label) in [
                    (Rotation::Original, "原方向"),
                    (Rotation::Left, "左转 90°"),
                    (Rotation::Right, "右转 90°"),
                    (Rotation::Half, "180°"),
                ] {
                    ui.selectable_value(&mut fx.rotation, value, label);
                }
                ui.checkbox(&mut fx.mirror, "水平镜像");
                ui.checkbox(&mut fx.flip, "上下翻转");
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("抠像");
                if ui.selectable_label(fx.key.is_none(), "关闭").clicked() {
                    fx.key = None;
                }
                for (screen, label) in [(Screen::Green, "绿幕"), (Screen::Blue, "蓝幕")] {
                    if ui
                        .selectable_label(fx.key.is_some_and(|k| k.screen == screen), label)
                        .clicked()
                    {
                        fx.key.get_or_insert_with(Key::default).screen = screen;
                    }
                }
            });
            if let Some(key) = &mut fx.key {
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Slider::new(&mut key.threshold, 0..=100).text("保留门槛"));
                    ui.add(egui::Slider::new(&mut key.softness, 0..=100).text("边缘柔化"));
                    ui.add(egui::Slider::new(&mut key.despill, 0..=100).text("去溢色"));
                });
                ui.weak("背景残留时降低门槛。主体被抠除时提高门槛。底层画面会透过抠掉的部分。");
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Slider::new(&mut fx.brightness, -100..=100).text("亮度"));
                ui.add(egui::Slider::new(&mut fx.contrast, -100..=100).text("对比度"));
                ui.add(egui::Slider::new(&mut fx.saturation, -100..=100).text("饱和度"));
                if ui.small_button("黑白").clicked() {
                    fx.saturation = -100;
                }
                if ui.small_button("还原色彩").clicked() {
                    fx.brightness = 0;
                    fx.contrast = 0;
                    fx.saturation = 0;
                    fx.balance = Default::default();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::Slider::new(&mut fx.radius, 0..=50)
                        .suffix("%")
                        .text("圆角"),
                );
                ui.add(
                    egui::Slider::new(&mut fx.border, 0..=100)
                        .suffix("‰")
                        .text("边框"),
                );
                if fx.border != 0 {
                    ui.color_edit_button_srgb(&mut fx.border_rgb);
                }
                if ui.small_button("圆角白边").clicked() {
                    fx.radius = 12;
                    fx.border = 12;
                    fx.border_rgb = [255; 3];
                }
            });
            ui.horizontal_wrapped(|ui| {
                let mut enabled = fx.shadow.is_some();
                if ui.checkbox(&mut enabled, "图层投影").changed() {
                    fx.shadow = enabled.then(Shadow::default);
                }
                if ui.small_button("柔和阴影").clicked() {
                    fx.shadow = Some(Shadow::default());
                }
                if ui.small_button("暖色光晕").clicked() {
                    fx.shadow = Some(Shadow {
                        x: 0,
                        y: 0,
                        softness: 95,
                        opacity: 85,
                        rgb: [255, 182, 77],
                    });
                }
            });
            if let Some(shadow) = &mut fx.shadow {
                ui.horizontal_wrapped(|ui| {
                    ui.color_edit_button_srgb(&mut shadow.rgb);
                    ui.add(
                        egui::Slider::new(&mut shadow.opacity, 1..=100)
                            .suffix("%")
                            .text("投影浓度"),
                    );
                    ui.add(
                        egui::Slider::new(&mut shadow.softness, 0..=150)
                            .suffix("‰")
                            .text("柔化范围"),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::Slider::new(&mut shadow.x, -250..=250)
                            .suffix("‰")
                            .text("水平偏移"),
                    );
                    ui.add(
                        egui::Slider::new(&mut shadow.y, -250..=250)
                            .suffix("‰")
                            .text("垂直偏移"),
                    );
                });
                ui.weak("投影跟随抠像后的轮廓。偏移和柔化按显示短边计算，正值向右、向下。");
            }
            egui::CollapsingHeader::new("白平衡与中间调")
                .id_salt(("layer-balance", scene, id, canvas.key()))
                .show(ui, |ui| {
                    let b = &mut fx.balance;
                    ui.add(egui::Slider::new(&mut b.warmth, -100..=100).text("色温 · 冷 → 暖"));
                    ui.add(egui::Slider::new(&mut b.tint, -100..=100).text("色调 · 绿 → 品红"));
                    ui.add(
                        egui::Slider::new(&mut b.gamma, 50..=200)
                            .suffix("%")
                            .text("中间调"),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button("偏暖").clicked() {
                            b.warmth = 45;
                        }
                        if ui.small_button("偏冷").clicked() {
                            b.warmth = -45;
                        }
                        if ui.small_button("提亮中间调").clicked() {
                            b.gamma = 130;
                        }
                        if ui.small_button("还原白平衡").clicked() {
                            b.warmth = 0;
                            b.tint = 0;
                        }
                    });
                    pick = ui
                        .add_enabled(can_pick, egui::Button::new("点选灰白参考…"))
                        .on_disabled_hover_text("请先完成其他编辑，并将该层设为显示且完全不透明。")
                        .clicked();
                    ui.weak("参考点只校正色温与色调。中间调默认 100%，提高可提亮暗部。");
                });
            ui.weak("圆角半径与边框宽度按图层短边计算。修改只影响预览，切到直播后才会播出。");
        });
    if copy {
        let settings = *fx;
        layer.layout_mut(other).effects = settings;
    }
    pick
}

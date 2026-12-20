use eframe::egui;
use orange_program::{
    canvas::Canvas,
    scene::{
        Layer,
        effects::{Key, Rotation, Screen},
    },
};

pub(super) fn panel(ui: &mut egui::Ui, scene: u32, layer: &mut Layer, canvas: Canvas) {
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
            ui.weak("圆角半径与边框宽度按图层短边计算。修改只影响预览，切到直播后才会播出。");
        });
    if copy {
        let settings = *fx;
        layer.layout_mut(other).effects = settings;
    }
}

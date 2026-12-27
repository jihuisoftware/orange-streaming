use super::{Input, Layer, Rect, Scene, egui, motion::Timeline};
use orange_program::scene::ticker::{Direction, Ticker};

pub(super) fn add(scene: &mut Scene) -> Result<u32, &'static str> {
    let id = scene.add(Input::Text {
        text: "欢迎来到直播间，喜欢的话请点个关注".into(),
        rgb: [255; 3],
        size: 40,
    })?;
    let layer = scene.layers.last_mut().unwrap();
    layer.landscape.bounds = Rect {
        x: 40,
        y: 802,
        w: 920,
        h: 100,
    };
    layer.portrait.bounds = Rect {
        x: 50,
        y: 775,
        w: 900,
        h: 65,
    };
    layer.ticker = Some(Ticker::default());
    Ok(id)
}

pub(super) fn controls(ui: &mut egui::Ui, layer: &mut Layer, timeline: &mut Timeline) {
    let mut enabled = layer.ticker.is_some();
    ui.horizontal_wrapped(|ui| {
        if ui.checkbox(&mut enabled, "开启滚动文字").changed() {
            layer.ticker = enabled.then(Ticker::default);
            if enabled {
                timeline.play(0);
            }
        }
        if enabled
            && ui
                .small_button("重播滚动")
                .on_hover_text("从头预览草稿中的滚动文字、计时器和图层动效。")
                .clicked()
        {
            timeline.play(0);
        }
    });
    let Some(ticker) = &mut layer.ticker else {
        return;
    };
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut ticker.direction, Direction::Left, "向左滚动");
        ui.selectable_value(&mut ticker.direction, Direction::Right, "向右滚动");
        ui.add(
            egui::DragValue::new(&mut ticker.speed)
                .range(Ticker::SPEED)
                .prefix("速度 ")
                .suffix(" px/s"),
        )
        .on_hover_text("以 720p 为基准，速度和间距随输出分辨率缩放。");
    });
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut ticker.from_edge, "从边缘进入");
        ui.checkbox(&mut ticker.repeat, "循环滚动");
        if ticker.repeat {
            ui.add(
                egui::DragValue::new(&mut ticker.gap)
                    .range(Ticker::GAP)
                    .prefix("间距 ")
                    .suffix(" px"),
            );
        }
    });
    ui.horizontal_wrapped(|ui| {
        let mut plate = ticker.background.is_some();
        if ui.checkbox(&mut plate, "文字条底色").changed() {
            ticker.background = if plate {
                Ticker::default().background
            } else {
                None
            };
        }
        if let Some(rgb) = &mut ticker.background {
            ui.color_edit_button_srgb(rgb);
        }
        if !ticker.repeat {
            ui.weak("滚出后整层隐藏，重新切入场景时再播。");
        }
    });
}

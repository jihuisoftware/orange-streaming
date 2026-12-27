use super::{Layer, Rect, egui, motion::Timeline};
use orange_program::{
    end_timer,
    scene::timer::{Finish, Timer},
};

pub(super) fn place(layer: &mut Layer, opening: bool) {
    layer.landscape.bounds = if opening {
        Rect {
            x: 65,
            y: 680,
            w: 340,
            h: 200,
        }
    } else {
        Rect {
            x: 300,
            y: 390,
            w: 400,
            h: 220,
        }
    };
    layer.portrait.bounds = if opening {
        Rect {
            x: 90,
            y: 720,
            w: 580,
            h: 145,
        }
    } else {
        Rect {
            x: 150,
            y: 430,
            w: 700,
            h: 140,
        }
    };
}

pub(super) fn controls(ui: &mut egui::Ui, timer: &mut Timer, viewer: &mut Timeline) {
    let was = timer.countdown;
    ui.horizontal_wrapped(|ui| {
        if ui.selectable_label(was.is_some(), "画面倒计时").clicked() && was.is_none() {
            timer.countdown = Some(60);
        }
        if ui.selectable_label(was.is_none(), "画面正计时").clicked() {
            timer.countdown = None;
            timer.finish = Finish::Zero;
        }
        ui.label("数字");
        ui.color_edit_button_srgb(&mut timer.rgb);
        ui.add(
            egui::DragValue::new(&mut timer.size)
                .range(12..=160)
                .prefix("字号 "),
        );
    });
    if let Some(seconds) = &mut timer.countdown {
        ui.horizontal_wrapped(|ui| {
            ui.label("时长");
            ui.add(
                egui::DragValue::new(seconds)
                    .range(1..=end_timer::MAX_SECONDS)
                    .suffix(" 秒"),
            );
            for (n, label) in [(30, "30 秒"), (60, "1 分钟"), (300, "5 分钟")] {
                ui.selectable_value(seconds, n, label);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut timer.bar, "剩余进度条");
            ui.label("最后变色");
            ui.add(
                egui::DragValue::new(&mut timer.warning_seconds)
                    .range(0..=end_timer::MAX_SECONDS)
                    .suffix(" 秒"),
            )
            .on_hover_text("0 关闭变色。大于总时长时，全程使用提示色。");
            ui.color_edit_button_srgb(&mut timer.warning_rgb);
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("到时");
            ui.selectable_value(&mut timer.finish, Finish::Zero, "显示零");
            ui.selectable_value(&mut timer.finish, Finish::Hide, "隐藏计时器");
            if ui
                .selectable_label(matches!(timer.finish, Finish::Message { .. }), "显示文字")
                .clicked()
                && !matches!(timer.finish, Finish::Message { .. })
            {
                timer.finish = Finish::Message {
                    text: "即将开始".into(),
                };
            }
        });
        if let Finish::Message { text } = &mut timer.finish {
            ui.add(
                egui::TextEdit::singleline(text)
                    .char_limit(32)
                    .hint_text("结束文字"),
            );
        }
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("预览最后 5 秒").clicked() {
                viewer.play(u64::from(seconds.saturating_sub(5)) * 1000);
            }
            if ui.small_button("查看归零").clicked() {
                viewer.inspect(seconds.saturating_mul(1000));
            }
        });
        ui.weak("计时从切入第一帧开始。需在自动切场或场景轮播中另选计时器归零条件。单独添加计时器不会切场或下播。");
    } else {
        ui.weak("从切入场景的第一帧开始累计，重新切入时归零。");
    }
    if was != timer.countdown {
        viewer.inspect(0);
    }
    ui.weak("重播、暂停和定位只影响草稿计时与动效。横竖屏共用时长。");
}

//! One readout shared by rehearsal, independent production and Windows rooms.
use eframe::egui;
use orange_program::mix::loudness::Reading;

pub(crate) fn live(ui: &mut egui::Ui, outputs: &serde_json::Value) {
    let readings = ["stream", "recording", "monitor"]
        .map(|bus| serde_json::from_value(outputs[bus]["loudness"].clone()).ok());
    if readings.iter().any(Option::is_some) {
        panel(ui, readings, false);
    }
}

pub(crate) fn panel(ui: &mut egui::Ui, readings: [Option<Reading>; 3], preview: bool) -> bool {
    let mut reset = false;
    let title = if preview {
        "预演响度 · LUFS"
    } else {
        "节目混音响度 · LUFS"
    };
    ui.collapsing(title, |ui| {
        ui.horizontal_wrapped(|ui| {
            if let Some(first) = readings.iter().flatten().next() {
                ui.label(format!("已测 {:.1} 秒", first.tenths as f64 / 10.));
            }
            if preview {
                reset = ui
                    .small_button("重新测量预演")
                    .on_hover_text("仅重置三列响度，保留音频路由、延迟和正在进行的试录")
                    .clicked();
            }
        });
        egui::Grid::new("loudness-grid")
            .striped(true)
            .spacing([10., 4.])
            .show(ui, |ui| {
                for title in ["混音", "瞬时", "短时", "累计", "最高短时"] {
                    ui.strong(title);
                }
                ui.end_row();
                for (name, reading) in ["推流", "录制", "监听"].into_iter().zip(readings) {
                    let r = reading.unwrap_or_default();
                    ui.label(name);
                    for (value, minimum) in [
                        (r.momentary, 4),
                        (r.short, 30),
                        (r.integrated, 4),
                        (r.max_short, 30),
                    ] {
                        ui.label(r.display(value, minimum));
                    }
                    ui.end_row();
                }
            });
        ui.weak("瞬时 0.4 秒，短时 3 秒。累计为门控估算值。— 表示极低或未达到门限。");
        ui.weak(if preview {
            "只测预演混音。比较同一句话在不同设置下的响度前，请重新测量。"
        } else {
            "自本场混音开始计算。即使未连接、暂停录制或未试听也会计入。请另行核对实际输出。"
        });
    });
    reset
}

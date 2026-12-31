//! Opening controls belong to this local setup, outside the portable scene.
use eframe::egui;
pub(crate) use orange_program::scene::capture::curtain::Opening;

pub(crate) fn apply(config: &mut serde_json::Value, selection: &Opening) {
    if selection.active() {
        config["opening_inputs"] = serde_json::json!(selection);
    }
}

pub(crate) fn show(
    ui: &mut egui::Ui,
    selection: &mut Opening,
    scene: bool,
    editor: Option<&crate::relay::scenes::Editor>,
    controls: &mut super::curtain::Panel,
) {
    if !scene {
        if selection.active() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "开场输入保护仅用于本机场景，当前模式不生效。",
            );
        }
        return;
    }
    ui.collapsing("开场输入保护", |ui| {
        ui.weak("从第一帧开始遮挡，从首个音频块开始静音。开播后可逐项核对并恢复。");
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut selection.picture.screens, "遮挡窗口和显示器");
            ui.checkbox(&mut selection.picture.cameras, "遮挡摄像头");
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut selection.audio.microphone, "静音麦克风");
            ui.checkbox(&mut selection.audio.system, "静音系统声");
            if ui.button("保护全部输入").clicked() {
                selection.picture.screens = true;
                selection.picture.cameras = true;
                selection.audio.microphone = true;
                selection.audio.system = true;
            }
        });
        ui.weak("此窗口下次开播沿用勾选项，关闭后不保存。采集和编辑预览继续，媒体、测试音及主持声音仍可播出。");
    });
    controls.setup_masks(
        ui,
        &mut selection.masks,
        editor.and_then(|e| e.opening_picture()),
    );
    if selection.active() {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("开场保护 · {}", selection.summary()),
        );
    }
}

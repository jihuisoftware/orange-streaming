use super::*;
use orange_program::mix::SpeechEq;

pub(super) const CLEAR: SpeechEq = SpeechEq {
    low_db: -4,
    mid_db: 3,
    high_db: 1,
};
pub(super) const WARM: SpeechEq = SpeechEq {
    low_db: 3,
    mid_db: 0,
    high_db: -3,
};

fn channel(ui: &mut egui::Ui, name: &str, slot: &mut Option<SpeechEq>) {
    ui.push_id(("speech_eq", name), |ui| {
        let mut enabled = slot.is_some();
        if ui.checkbox(&mut enabled, format!("{name}均衡")).changed() {
            *slot = enabled.then(SpeechEq::default);
        }
        let Some(eq) = slot else { return };
        ui.horizontal_wrapped(|ui| {
            for (label, preset) in [
                ("清晰", CLEAR),
                ("温暖", WARM),
                ("平直", SpeechEq::default()),
            ] {
                if ui
                    .selectable_label(*eq == preset, format!("{name} · {label}"))
                    .clicked()
                {
                    *eq = preset;
                }
            }
        });
        let bands = [
            ("低频", &mut eq.low_db),
            ("中频", &mut eq.mid_db),
            ("高频", &mut eq.high_db),
        ];
        for ((label, value), hz) in bands.into_iter().zip(SpeechEq::HZ) {
            ui.add(
                egui::Slider::new(value, SpeechEq::GAIN)
                    .text(format!("{label} {hz} Hz"))
                    .suffix(" dB"),
            );
        }
    });
}

pub(super) fn settings(ui: &mut egui::Ui, fx: &mut Effects, role: bool) {
    ui.weak("压缩后调节音色。先尝试削减偏重的频段，提升时留意输出过载。");
    channel(ui, "麦克风", &mut fx.mic_eq);
    if role {
        channel(ui, "角色语音", &mut fx.presenter_eq);
    }
}

pub(crate) fn controls(ui: &mut egui::Ui, fx: &mut Effects, role: bool) {
    ui.collapsing("人声三段均衡", |ui| settings(ui, fx, role));
}

//! The operator confirms the live capture and existing sends. No duration
//! is stored in a room or automatically chosen on reconnect.
use super::*;
use orange_program::mix::input_mute::{Capture, DURATIONS, TimedMicrophone, routed};

pub(super) fn eligible(mix: &Value, levels: &Levels) -> Option<Capture> {
    if mix["microphone_timer"]["version"] != 1 || !routed(levels) {
        return None;
    }
    Capture::current(&mix["microphone"])
}

pub(super) fn countdown(ui: &mut egui::Ui, mix: &Value, s: Status) {
    if s.locks().microphone {
        return;
    }
    let Some(ms) = mix["microphone_timer"]["remaining_ms"].as_u64() else {
        return;
    };
    let text = if ms == 0 || s.pending {
        "麦克风限时解锁 · 请等待静音锁确认".into()
    } else {
        format!("麦克风限时解锁 · 最多剩余 {} 秒", ms.div_ceil(1000))
    };
    ui.colored_label(ui.visuals().warn_fg_color, text);
}

pub(super) fn buttons(ui: &mut egui::Ui, c: &Confirmation, s: Status) -> Option<Edit> {
    let capture = c.capture?;
    ui.weak("限时解锁只影响麦克风。到时或切备用、修改混音、信号中断、设备重连时自动恢复静音锁。下方常规解锁不限时。");
    let mut edit = None;
    ui.horizontal_wrapped(|ui| {
        for seconds in DURATIONS {
            if ui.button(format!("仅解锁 {seconds} 秒")).clicked() {
                edit = Some(Edit::TimedMicrophone(TimedMicrophone {
                    capture,
                    seconds,
                    revision: c.revision,
                    mix: c.mix,
                    gate: c.gate,
                    through_48k: s.through_48k,
                }));
            }
        }
    });
    edit
}

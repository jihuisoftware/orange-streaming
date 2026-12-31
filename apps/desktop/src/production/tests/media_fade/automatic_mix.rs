//! Use the same encoded video and audio assertions as manual linked takes.
use super::*;
use orange_program::scene::automation::{Event as Scheduled, Phase};

pub(super) fn arm(
    panel: &mut Panel,
    desk: &mut PlacementDesk,
    ctx: &egui::Context,
    name: &str,
    slot: &str,
    smooth: bool,
) {
    desk.click(name);
    ready(desk);
    panel.transition.set(Default::default());
    let mut click = |p: &mut Panel, label: &str| {
        preload::click_in(ctx, p, &mut desk.editor, label, &["studio-check"]);
    };
    click(panel, "预载预览素材");
    let before = preload::ready(active(panel));
    assert_eq!(before["scene"]["preload"]["automatic_mix"], true);
    let choose = format!("安排并调用混音 {slot}…");
    click(panel, &choose);
    assert!(panel.automatic.reviewing());
    click(panel, "返回预览");
    assert!(!panel.automatic.reviewing());
    click(panel, &choose);
    if smooth {
        click(panel, "渐变 1000 ms");
    }
    click(panel, &format!("确认自动切场并调用 {slot}"));
    let armed = wait(active(panel), |s| {
        s["scene"]["automatic"]["event"]["phase"] == "armed"
            && s["scene"]["automatic"]["event"]["mix_slot"] == slot
    });
    assert_eq!(before["scene"]["version"], armed["scene"]["version"]);
    assert_eq!(before["mix"]["version"], armed["mix"]["version"]);
    assert!(
        crate::production::automation::summary(&armed)
            .unwrap()
            .contains(&format!("联动混音 {slot}"))
    );
}

pub(super) fn history(log: &[u8], marks: [u64; 3]) -> Value {
    let events: Vec<Scheduled> = std::str::from_utf8(log)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter_map(|row| row.get("auto_scene").cloned())
        .map(|event| serde_json::from_value(event).unwrap())
        .collect();
    assert_eq!(events.len(), 7);
    for (i, e) in events.iter().enumerate() {
        assert!(e.valid());
        assert_eq!(json!(e.mix_slot), if i < 3 { "A" } else { "B" });
    }
    assert_eq!(events[2].phase, Phase::Applied);
    assert_eq!(events[2].triggered_48k, Some(marks[1]));
    assert_eq!(events[2].sample_48k, events[0].armed_48k + 480_000);
    assert!(events[4].delay_change.unwrap().paused);
    assert!(events[6].early);
    assert_eq!(events[6].phase, Phase::Applied);
    assert_eq!(events[6].triggered_48k, Some(marks[2]));
    assert_eq!(events[6].sample_48k, marks[2]);
    json!({"detached_start_48k":events[0].armed_48k, "delay_48k":480_000,
        "paused_then_early":true,"slots":["A","B"],"applied_48k":[marks[1],marks[2]],"receipts":events.len()})
}

#[test]
#[ignore = "packaged worker, local RTMP receivers, FFmpeg and software monitor"]
fn automatic_mix_switches_while_detached_and_on_early_take() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        println!(
            "Scheduled mix evidence {}",
            memory::trial(rate, memory::Mode::Automatic)
        );
    }
}

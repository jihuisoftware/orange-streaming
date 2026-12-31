use super::*;
use crate::relay::{Scene, mixer::Panel, request};
use orange_program::mix::Levels;

#[test]
#[ignore = "packaged Windows worker with an isolated profile and local recording"]
fn room_memories_keep_master_mute_and_reject_stale_recalls() {
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(home, path("LOCALAPPDATA"));
    let folder = home.join("mix-room");
    std::fs::create_dir(&folder).unwrap();
    let manager = manager();
    let mut scene = Scene::new(1, "studio-check".into());
    scene.add(orange_program::scene::Input::Pattern).unwrap();
    let (mut run, _, before) = local_scene(&manager, &folder, 1, 1, scene, false);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut panel = Panel::default();
    let mut press = |s: &Snapshot, label: &str| {
        click(label, |events| {
            let mut op = None;
            let frame = ctx.run(
                egui::RawInput {
                    events,
                    focused: true,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 2600.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        op = panel.live(ui, s, false);
                    });
                },
            );
            (frame, op)
        })
    };
    assert!(press(&before, "本场混音记忆").is_none());
    let v = before.mix["version"].as_u64().unwrap();
    let store = press(&before, "保存到混音 A").unwrap();
    run.send(store).unwrap();
    let mut alternate = Levels {
        mute_all: true,
        ..Default::default()
    };
    alternate.programme.percent = 27;
    alternate.routes.stream.programme = false;
    run.send(Action::SetLevels(v, alternate)).unwrap();
    let changed = run.wait(|s| s.mix["applied_version"] == v + 1);
    assert!(press(&changed, "调用 A…").is_none());
    assert!(press(&changed, "渐变 500 ms").is_none());
    assert!(press(&changed, "放弃本次操作").is_none());
    assert_eq!(run.snapshot().mix["version"], v + 1);
    assert!(press(&changed, "调用 A…").is_none());
    assert!(press(&changed, "渐变 2000 ms").is_none());
    let Some(Action::MixMemory(recall)) = press(&changed, "确认调用 A") else {
        panic!("expected recall")
    };
    assert_eq!(recall.fade_ms, 2000);
    run.send(Action::MixMemory(recall)).unwrap();
    let restored = run.wait(|s| s.mix["applied_version"] == v + 2);
    assert_eq!(
        restored.mix["levels"],
        json!(Levels {
            mute_all: true,
            ..Default::default()
        })
    );
    assert_eq!(restored.mix["memory_fade"]["duration_ms"], 2000);
    assert_eq!(restored.mix["outputs"]["recording"]["output"], 0);
    assert!(run.send(Action::MixMemory(recall)).is_err());
    run.send(Action::SetLevels(v + 2, alternate)).unwrap();
    let changed = run.wait(|s| s.mix["applied_version"] == v + 3);
    assert!(changed.mix["memory_fade"].is_null());
    assert!(press(&changed, "覆盖 A…").is_none());
    run.send(press(&changed, "确认覆盖 A").unwrap()).unwrap();
    let saved = run.wait(|s| s.mix["memory"]["revision"] == 3);
    assert_eq!(saved.mix["memory"]["slots"][0]["programme"]["percent"], 27);
    assert_eq!(saved.mix["memory"]["slots"][0]["mute_all"], false);
    assert!(press(&saved, "清除 A…").is_none());
    let clear = press(&saved, "确认清除 A").unwrap();
    request(
        manager.address,
        &manager.token,
        json!({"command":"set_standby","session_id":run.1,
        "expected":saved.standby.unwrap().clock_gate().unwrap(),"active":true}),
    )
    .unwrap()
    .unwrap();
    assert!(run.send(clear).is_err());
    run.send(Action::Stop).unwrap();
    let record =
        orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &run.1).unwrap();
    run.1.clear();
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    let count = record
        .events
        .iter()
        .filter(|(_, _, kind, _)| kind == "mix_memory")
        .count();
    assert_eq!(count, 3);
    eprintln!(
        "Room memory evidence {}",
        json!({"receipts":count,"rejected_stale":true,"rejected_standby":true,
        "fade_ms":2000,"direct_edit_ended_fade":true,"master_mute_kept":true,"cancel_kept_mix":true,"overwrite_gain":27,"sealed":true})
    );
}

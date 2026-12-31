#[cfg(any(windows, target_os = "macos"))]
mod regions;
use super::*;

#[test]
fn opening_masks_are_frozen_in_review_and_cleared_on_room_switch() {
    use orange_program::scene::{Rect, capture::curtain::regions::Change};
    let tmp = tempfile::tempdir().unwrap();
    let mut editor = editor(tmp.path());
    let mut p = Panel::new(&mut editor).unwrap();
    let mut file = default_recording(tmp.path().to_owned());
    file.canvas = Some(Canvas::Landscape);
    p.recording = Some(file);
    let first = p.config(&editor, &nonce().unwrap()).unwrap();
    p.review = Some(reviewed(first));
    let change = Change::Add {
        canvas: Canvas::Landscape,
        both: false,
        rect: Rect::FULL,
    };
    assert!(p.opening_inputs.masks.apply(change));
    assert!(p.confirm(&editor, &egui::Context::default()).is_err());
    assert!(p.active.is_none());
    let frozen = p.config(&editor, &nonce().unwrap()).unwrap();
    assert_eq!(
        frozen["opening_inputs"]["masks"]["landscape"][0],
        json!(Rect::FULL)
    );
    assert!(p.opening_inputs.masks.apply(Change::Add {
        canvas: Canvas::Portrait,
        both: false,
        rect: Rect::FULL
    }));
    assert!(p.config(&editor, &nonce().unwrap()).is_err());
    p.external = true;
    assert!(
        p.config(&editor, &nonce().unwrap())
            .unwrap()
            .get("opening_inputs")
            .is_none()
    );
    p.bind_room(2, tmp.path());
    assert!(p.opening_inputs.masks.is_empty());
}

#[test]
fn opening_inputs_change_requires_review_and_never_follows_external_output() {
    let tmp = tempfile::tempdir().unwrap();
    let mut editor = editor(tmp.path());
    let mut panel = Panel::new(&mut editor).unwrap();
    panel.recording = Some(default_recording(tmp.path().into()));
    let config = |p: &Panel| p.config(&editor, &nonce().unwrap()).unwrap();
    let initial = config(&panel);
    assert!(initial.get("opening_inputs").is_none());
    let scene = initial["scene"].clone();
    panel.review = Some(reviewed(initial));
    panel.opening_inputs.picture.screens = true;
    assert!(panel.confirm(&editor, &egui::Context::default()).is_err());
    assert!(panel.active.is_none());
    let guarded = config(&panel);
    assert_eq!(
        guarded["opening_inputs"]["picture"],
        json!({"screens":true,"cameras":false})
    );
    assert_eq!(guarded["scene"], scene);
    panel.review = Some(reviewed(guarded));
    panel.opening_inputs.audio.system = true;
    assert!(panel.confirm(&editor, &egui::Context::default()).is_err());
    panel.external = true;
    assert!(config(&panel).get("opening_inputs").is_none());
    panel.external = false;
    assert_eq!(config(&panel)["opening_inputs"]["audio"]["system"], true);
    panel.bind_room(2, tmp.path());
    assert!(!panel.opening_inputs.active());
}

#[test]
#[ignore = "disposable studio profile and packaged worker"]
fn opening_inputs_start_at_zero_and_survive_reattachment() {
    let (dir, mut editor, mut panel) = prepare("opening-desk");
    let _cleanup = background::Cleanup;
    panel.open = true;
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    for label in ["开场输入保护", "保护全部输入"] {
        preload::click_in(&ctx, &mut panel, &mut editor, label, &[]);
    }
    let selection = panel.opening_inputs.clone();
    begin(&mut panel, &editor);
    assert_eq!(panel.opening_inputs, selection);
    let first = settled(&panel, true, true);
    assert_eq!(first["scene"]["capture_cover"]["sample_48k"], 0);
    let mute = &first["mix"]["input_mute"]["last"];
    assert_eq!(mute["sample_48k"], 0);
    assert_eq!(mute["locks"], json!({"microphone":true,"system":true}));
    background::detach(&mut panel);
    drop(panel);
    let mut next = background::reopen(&mut editor);
    let after = settled(&next, true, true);
    assert_eq!(first["session_id"], after["session_id"]);
    assert_eq!(after["recording"]["run"], first["recording"]["run"]);
    assert_eq!(after["mix"]["input_mute"]["last"], *mute);
    stop(&mut next);
    assert_eq!(movies(&dir).len(), 1);
    println!(
        "Opening desk evidence {}",
        json!({"sample_48k":0, "selection":selection,
        "mute":mute, "same_recording":true, "same_session":true})
    );
}

fn settled(panel: &Panel, screens: bool, cameras: bool) -> Value {
    wait(panel.active.as_ref().unwrap(), |s| {
        let cover = &s["scene"]["capture_cover"];
        cover["pending"] == false
            && cover["mask"]["screens"] == screens
            && cover["mask"]["cameras"] == cameras
    })
}

#[test]
#[ignore = "disposable studio profile and packaged worker"]
fn capture_curtain_prearms_both_groups_and_survives_reattachment() {
    let (dir, mut editor, mut panel) = prepare("cover-desk");
    let _cleanup = background::Cleanup;
    panel.open = true;
    begin(&mut panel, &editor);
    let first = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 720
    });
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click =
        |p: &mut Panel, e: &mut Editor, label: &str| preload::click_in(&ctx, p, e, label, &[]);
    for label in ["采集画面遮挡", "遮挡窗口和显示器"] {
        click(&mut panel, &mut editor, label);
    }
    settled(&panel, true, false);
    click(&mut panel, &mut editor, "遮挡摄像头");
    let blocked = settled(&panel, true, true);
    click(&mut panel, &mut editor, "恢复摄像头…");
    click(&mut panel, &mut editor, "保持遮挡");
    assert_eq!(
        settled(&panel, true, true)["scene"]["capture_cover"]["revision"],
        blocked["scene"]["capture_cover"]["revision"]
    );
    background::detach(&mut panel);
    drop(panel);
    let mut next = background::reopen(&mut editor);
    let after = settled(&next, true, true);
    assert_eq!(first["session_id"], after["session_id"]);
    assert_eq!(after["recording"]["run"], first["recording"]["run"]);
    click(&mut next, &mut editor, "恢复摄像头…");
    click(&mut next, &mut editor, "确认恢复摄像头");
    settled(&next, true, false);
    click(&mut next, &mut editor, "恢复窗口和显示器…");
    click(&mut next, &mut editor, "确认恢复窗口和显示器");
    let done = settled(&next, false, false);
    assert_eq!(done["recording"]["run"], first["recording"]["run"]);
    assert_eq!(done["mix"]["levels"], first["mix"]["levels"]);
    assert_eq!(done["scene"]["version"], first["scene"]["version"]);
    stop(&mut next);
    assert_eq!(movies(&dir).len(), 1);
    let mut output = Vec::new();
    orange_sessions::export(
        &background::root(),
        1,
        first["session_id"].as_str().unwrap(),
        &mut output,
    )
    .unwrap();
    let events = std::str::from_utf8(&output)
        .unwrap()
        .lines()
        .filter_map(|line| {
            serde_json::from_str::<Value>(line)
                .unwrap()
                .get("capture_cover")
                .cloned()
        })
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 4);
    println!(
        "Curtain desk evidence {}",
        json!({"events":events,"same_recording":true,"same_mix":true,"same_session":true,"real_devices":false})
    );
}

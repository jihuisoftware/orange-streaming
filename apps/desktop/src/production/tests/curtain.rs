use super::*;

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

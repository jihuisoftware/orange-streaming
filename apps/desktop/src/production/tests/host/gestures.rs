use super::*;

#[test]
#[ignore = "packaged media and avatar workers, local Mandarin script and isolated recording"]
fn presenter_gestures_leave_speech_running_and_expire_on_handoff() {
    let (dir, _, mut p) = prepare("gesture-desk");
    let _cleanup = background::Cleanup;
    let mut editor = Editor::with_assets(Deck::default(), Ok(ImageStore::new(&dir))).independent();
    let asset = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    editor.select_actor(&asset, "Host");
    let sheet = json!({"version":1,"name":"小橘","opening":"","sheet":{"show_captions":true,"items":[
        {"title":"Greeting","text":"大家好，欢迎来到宠物街。小橘猫和小狗都来到了花园，今天一起看它们玩耍吧。".repeat(3)}]}});
    fs::write(dir.join("presenter.json"), sheet.to_string()).unwrap();
    p.host_profile(&dir);
    p.host.enabled = true;
    begin(&mut p, &editor);
    let initial = wait(current(&p), |s| s["scene"]["version"] == 0);
    assert!(initial["gesture"].is_null());
    let mut scene = Scene::new(3, "Presentation".into());
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    current(&p)
        .fixture_command(json!({"command":"take_scene","expected":0,"scene":scene,"captures":{}}))
        .unwrap();
    let live = wait(current(&p), |s| {
        s["gesture"]["greet_ms"] == 1200 && cursor(s) > 30000
    });
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    p.open = true;
    let click =
        |p: &mut Panel, e: &mut Editor, label: &str| preload::click_in(&ctx, p, e, label, &[]);
    click(&mut p, &mut editor, "打招呼");
    let done = wait(current(&p), |s| {
        s["gesture"]["last"]["phase"] == "completed"
    });
    assert!(cursor(&done) > cursor(&live) + 48000);
    assert_eq!(live["scene"]["renderer_pid"], done["scene"]["renderer_pid"]);
    let old_edit = json!({"command":"presenter_gesture","edit":{"revision":done["gesture"]["revision"],"action":"blink"}});
    click(&mut p, &mut editor, "打招呼");
    let active = wait(current(&p), |s| s["gesture"]["last"]["phase"] == "running");
    press(&mut p, &mut editor, egui::Key::F7, true);
    let suspended = held(&p, true);
    assert!(suspended["gesture"].is_null());
    assert!(current(&p).fixture_command(old_edit.clone()).is_err());
    release(&mut p, &mut editor, &suspended);
    let back = wait(current(&p), |s| {
        s["gesture"]["last"]["phase"] == "cancelled"
    });
    assert!(current(&p).fixture_command(old_edit).is_err());
    p.open = true;
    click(&mut p, &mut editor, "眨眼");
    let blink = wait(current(&p), |s| {
        s["gesture"]["last"]["action"] == "blink" && s["gesture"]["last"]["phase"] == "completed"
    });
    assert_eq!(blink["recording"]["run"], live["recording"]["run"]);
    assert_eq!(
        blink["scene"]["renderer_pid"],
        live["scene"]["renderer_pid"]
    );
    assert!(cursor(&blink) > cursor(&active));
    stop(&mut p);
    println!(
        "Gesture desk evidence {}",
        json!({"script_before":cursor(&live),"script_after":cursor(&done),
        "first":done["gesture"]["last"],"interrupted":back["gesture"]["last"],"blink":blink["gesture"]["last"],
        "old_command_rejected":true,"same_renderer":true,"same_recording":true})
    );
}

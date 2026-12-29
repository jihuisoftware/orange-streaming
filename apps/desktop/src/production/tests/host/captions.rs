use super::*;

#[test]
#[ignore = "packaged workers, local Mandarin script and temporary recording"]
fn studio_live_captions_do_not_change_the_notebook_or_restart_speech() {
    let (dir, _, mut p) = prepare("caption-controller");
    let _cleanup = background::Cleanup;
    let asset = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    };
    let deck = Deck::default();
    let mut scene = Scene::new(1, "Caption room".into());
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    editor.select_actor(&asset, "Host");
    let plan = dir.join("presenter.json");
    let notebook = json!({"version":1,"name":"小橘","opening":"","sheet":{"show_captions":true,
        "items":[{"kind":"product","title":"直播预告","text":"欢迎来到我们的直播间。接下来我们将带大家参观今天的宠物街。".repeat(6)}]}});
    fs::write(&plan, notebook.to_string()).unwrap();
    p.host_profile(&dir);
    p.host.enabled = true;
    p.open = true;
    begin(&mut p, &editor);
    wait(current(&p), |s| s["scene"]["version"] == 0);
    current(&p)
        .fixture_command(json!({"command":"take_scene","expected":0,"scene":scene,"captures":{}}))
        .unwrap();
    let before = wait(current(&p), |s| {
        s["rundown"]["state"] == "playing" && cursor(s) > 30000
    });
    let saved = fs::read(&plan).unwrap();
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    for label in [
        "直播字幕",
        "竖屏字幕",
        "大字双行",
        "横屏字幕",
        "显示播报文字",
        "下方卡片",
    ] {
        preload::click_in(&ctx, &mut p, &mut editor, label, &[]);
    }
    assert_eq!(current(&p).state().snapshot["live_captions"]["revision"], 0);
    preload::click_in(&ctx, &mut p, &mut editor, "应用本场字幕", &[]);
    let active = wait(current(&p), |s| {
        s["live_captions"]["revision"] == 1 && s["live_captions"]["pending"] == false
    });
    let captions = &active["live_captions"]["active"];
    assert_eq!(captions["landscape"]["speech"], false);
    assert_eq!(captions["portrait"]["style"]["theme"], "yellow");
    assert_eq!(captions["portrait"]["style"]["lines"], 2);
    assert_eq!(active["card"]["id"], Value::Null);
    press(&mut p, &mut editor, egui::Key::F7, true);
    let human = held(&p, true);
    assert_eq!(human["live_captions"], active["live_captions"]);
    let resumed = release(&mut p, &mut editor, &human);
    assert_eq!(resumed["live_captions"], active["live_captions"]);
    for label in ["恢复开播排版", "应用本场字幕"] {
        preload::click_in(&ctx, &mut p, &mut editor, label, &[]);
    }
    let end = wait(current(&p), |s| {
        s["live_captions"]["revision"] == 2
            && s["live_captions"]["pending"] == false
            && cursor(s) > cursor(&before) + 24000
    });
    assert_eq!(
        end["live_captions"]["active"],
        before["live_captions"]["original"]
    );
    assert_eq!(
        before["scene"]["renderer_pid"],
        end["scene"]["renderer_pid"]
    );
    assert_eq!(before["recording"]["run"], end["recording"]["run"]);
    stop(&mut p);
    assert_eq!(saved, fs::read(&plan).unwrap());
    eprintln!(
        "Caption desk evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"pointer":true,"revisions":2,
        "unchanged_notebook":true,"same_renderer":true,"same_recording":true,"handoff_retained":true,"restored":true,
        "initial_cursor":cursor(&before),"final_cursor":cursor(&end)})
    );
}

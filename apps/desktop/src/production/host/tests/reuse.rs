//! Reuse one spoken item and the opening from the actual session journal.
use super::*;
use crate::production::tests::{begin, path, prepare, stop, wait};
use orange_program::scene::{Input, Scene};

#[test]
#[ignore = "packaged worker, local Mandarin voice, isolated studio and FFmpeg"]
fn programme_versions_reuse_in_a_new_recording() {
    let (dir, _, mut panel) = prepare("reuse-session");
    let (editor, asset) = fixture(&dir);
    let file = dir.join("presenter.json");
    let mut original = Plan {
        opening: "欢迎来到今天的动物直播间。".into(),
        ..Default::default()
    };
    original.sheet = serde_json::from_value(json!({
        "opening_gestures":[{"at_ms":0,"action":"blink"}],
        "items":[{"title":"Park","text":"小狗在草地上玩球。"},
            {"title":"Garden","text":"今天带大家去花园里看看晒太阳的小橘猫。","kind":"closing",
                "gestures":[{"at_ms":240,"action":"greet"}]}]
    }))
    .unwrap();
    original.save(&file).unwrap();
    let home = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let mut first = String::new();
    let mut rows = vec![];
    for index in 0..2 {
        panel.host_profile(&dir);
        panel.host.enabled = true;
        let draft = Plan::load(&file).unwrap();
        begin(&mut panel, &editor);
        let run = panel.active.as_ref().unwrap();
        let live = wait(run, |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 550
        });
        let session = live["session_id"].as_str().unwrap().to_owned();
        assert_ne!(first, session);
        let mut scene = Scene::new(3, "Test".into());
        scene.add(Input::Pattern).unwrap();
        scene
            .add(Input::Avatar {
                digest: asset.content_digest().unwrap().into(),
            })
            .unwrap();
        run.send(json!({"command":"take_scene","scene":scene,"expected":live["scene"]["version"],"captures":{}}));
        let done = wait(run, |s| s["rundown"]["state"] == "completed");
        assert_eq!(done["gesture_cue"]["mark"]["at_ms"], 240);
        assert_eq!(done["gesture_cue"]["segment"], 2);
        assert_eq!(done["gesture"]["last"]["phase"], "completed");
        assert!(done["gesture"]["last"]["rendered_48k"].is_u64());
        stop(&mut panel);
        let log = orange_sessions::record(&home, 1, &session).unwrap();
        assert_eq!(log.opening, original.opening);
        assert_eq!(log.rundown.items, draft.sheet.items);
        assert_eq!(
            log.rundown.opening_gestures,
            original.sheet.opening_gestures
        );
        assert_eq!(log.rundown.review_answers, index == 1);
        assert_eq!(log.recordings.len(), 1);
        assert!(log.recordings[0].complete);
        let (speech_ms, peak) = catalogue::recorded_voice(Path::new(&log.recordings[0].path));
        rows.push(
            json!({"segments":log.rundown.items.len(),"active_speech_ms":speech_ms,"peak":peak,
            "cue":done["gesture_cue"],"action":done["gesture"]["last"],"sealed":true,
            "review_answers":log.rundown.review_answers}),
        );
        if index == 0 {
            first = session;
            let mut current = Plan {
                opening: "临时开场".into(),
                ..Default::default()
            };
            current.sheet.items =
                serde_json::from_value(json!([{"title":"Other","text":"小狐狸准备出发了。"}]))
                    .unwrap();
            current.save(&file).unwrap();
            panel.host_profile(&dir);
            let review = crate::history::tests::select_programme_version(&home, &first);
            panel.review_script(review);
            let ctx = egui::Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            for text in ["选用第 1 段", "追加到末尾"] {
                catalogue::click(&ctx, &mut panel.host, &editor, text);
                assert!(Plan::load(&file).unwrap() == current);
            }
            catalogue::click(&ctx, &mut panel.host, &editor, "将所选内容应用到草稿");
            let applied = Plan::load(&file).unwrap();
            assert_eq!(
                applied.sheet.items,
                [
                    current.sheet.items[0].clone(),
                    original.sheet.items[1].clone()
                ]
            );
            assert!(
                applied.sheet.review_answers && applied.sheet.show_captions && !panel.host.enabled
            );
            catalogue::click(&ctx, &mut panel.host, &editor, "撤销本次复用");
            assert!(Plan::load(&file).unwrap() == current);
            let again = crate::history::tests::select_programme_version(&home, &first);
            panel.review_script(again);
            for text in ["选用第 1 段", "追加到末尾", "将所选内容应用到草稿"] {
                catalogue::click(&ctx, &mut panel.host, &editor, text);
            }
            assert!(Plan::load(&file).unwrap() == applied);
        }
    }
    let saved = orange_sessions::record(&home, 1, &first).unwrap();
    assert_eq!(saved.rundown.items, original.sheet.items);
    eprintln!(
        "Version studio evidence {}",
        json!({"shows":rows,"selected_one":true,"opening_copied":true,
        "preview_kept_draft":true,"undo_verified":true,"original_unchanged":true,"distinct_sessions":true})
    );
}

use super::*;
use orange_program::scene::media::{Trim, cue::Event};

#[test]
#[ignore = "isolated studio, disposable WAV and packaged worker"]
fn media_cue_buttons_recover_a_prepared_position_and_retime_a_media_end_take() {
    let (dir, _, mut p) = prepare("media-cue");
    let _cleanup = background::Cleanup;
    let mut deck = Deck::default();
    let mut scene = tone(&dir);
    scene.id = 1;
    if let Input::Media { clip } = &mut scene.layers[0].input {
        clip.trim = Trim {
            start_ms: 500,
            end_ms: Some(3795),
        };
    }
    deck.scenes[0] = scene.clone();
    let mut editor =
        Editor::with_assets(deck, Ok(ImageStore::new(&background::root()))).independent();
    let ctx = egui::Context::default();
    let deadline = Instant::now() + Duration::from_secs(10);
    while editor.ready().is_none() {
        assert!(Instant::now() < deadline);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| editor.edit(ui, |_| Ok(())));
        });
        thread::sleep(Duration::from_millis(20));
    }
    begin(&mut p, &editor);
    editor.live_output(true);
    p.open = true;
    ctx.style_mut(|s| s.animation_time = 0.);
    let click = |p: &mut Panel, e: &mut Editor, label: &str| {
        preload::click_in(&ctx, p, e, label, &["fixture.wav"])
    };
    let first = wait(run(&p), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 400
    });
    let id = first["session_id"].as_str().unwrap();
    let ready = |p: &Panel, n: u64| {
        let state = wait(run(p), |s| {
            s["scene"]["media_cue"]["slot"]["phase"] == "ready"
        });
        assert_eq!(
            state["scene"]["media_cue"]["slot"]["target"]["source_ms"],
            n
        );
        assert_eq!(state["session_id"], id);
    };
    click(&mut p, &mut editor, "播出素材");
    click(&mut p, &mut editor, "定位播出素材…");
    click(&mut p, &mut editor, "入点");
    click(&mut p, &mut editor, "准备定位");
    ready(&p, 500);
    click(&mut p, &mut editor, "放弃已准备的定位");
    let state = wait(run(&p), |s| {
        s["scene"]["media_cue"]["last"]["outcome"] == "discarded"
    });
    assert_eq!(state["scene"]["media_revision"], 0);
    click(&mut p, &mut editor, "定位播出素材…");
    click(&mut p, &mut editor, "+5 秒");
    click(&mut p, &mut editor, "准备定位");
    ready(&p, 3794);
    background::detach(&mut p);
    drop(p);
    let mut p = background::reopen(&mut editor);
    p.open = true;
    ready(&p, 3794);
    click(&mut p, &mut editor, "播出素材");
    click(&mut p, &mut editor, "确认定位并暂停");
    let held = wait(run(&p), |s| s["scene"]["media"][0]["paused"] == true);
    assert_eq!(held["scene"]["media"][0]["position"], 3294 * 48);
    assert_eq!(held["scene"]["media_revision"], 1);
    let next = Scene::new(2, "Second".into());
    arm(
        &p,
        &held,
        &next,
        Trigger::MediaEnd {
            layer: 1,
            media_revision: 1,
        },
        Transition::default(),
    );
    thread::sleep(Duration::from_millis(320));
    click(&mut p, &mut editor, "定位播出素材…");
    click(&mut p, &mut editor, "入点");
    click(&mut p, &mut editor, "准备定位");
    ready(&p, 500);
    click(&mut p, &mut editor, "确认定位并播放");
    let played = wait(run(&p), |s| {
        s["scene"]["media_cue"]["last"]["outcome"] == "playing"
    });
    let at = played["scene"]["media_cue"]["last"]["sample_48k"]
        .as_u64()
        .unwrap();
    let done = wait(run(&p), |s| s["scene"]["version"] == 1);
    let expected = at + (3295 * 48u64).div_ceil(1920) * 1920;
    assert_eq!(done["scene"]["sample_48k"], expected);
    assert_eq!(
        done["scene"]["automatic"]["event"]["triggered_48k"],
        expected
    );
    assert_eq!(done["scene"]["media_cue"]["revision"], 0);
    assert_eq!(done["recording"]["run"], first["recording"]["run"]);
    assert_eq!(editor.ready().unwrap(), &scene);
    stop(&mut p);
    let mut bytes = vec![];
    orange_sessions::export(&background::root(), 1, id, &mut bytes).unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(!text.contains("fixture.wav"));
    let events: Vec<Event> = text
        .lines()
        .filter_map(|line| {
            let v: Value = serde_json::from_str(line).unwrap();
            v.get("media_cue")
                .map(|v| serde_json::from_value(v.clone()).unwrap())
        })
        .collect();
    assert_eq!(events.len(), 3);
    assert_eq!(events[2].sample_48k, at);
    assert!(
        orange_sessions::record(&background::root(), 1, id)
            .unwrap()
            .recordings[0]
            .complete
    );
    println!(
        "Cue desk evidence {}",
        json!({"reattached":true,"draft_preserved":true,"sealed":true,"events":events,"triggered_48k":expected,"trim_ms":[500,3795]})
    );
}

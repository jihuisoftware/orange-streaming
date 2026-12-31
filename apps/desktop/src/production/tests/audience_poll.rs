//! Test the entire rehearsal through the same right-hand controls as a show.
use super::*;
#[cfg(windows)]
mod announcements;

fn load_preview(ctx: &egui::Context, editor: &mut Editor, expected: u32) {
    let deadline = Instant::now() + Duration::from_secs(12);
    while editor.ready().is_none() {
        assert!(
            Instant::now() < deadline,
            "timed out loading shot {expected}"
        );
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                editor.edit(ui, |deck| {
                    assert_eq!(deck.selected, expected);
                    Ok(())
                })
            });
        });
        thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(editor.ready().unwrap().id, expected);
}

#[test]
#[ignore = "packaged worker and private local recording profile"]
fn rehearse_a_poll_without_destinations_and_end_it_early() {
    let (dir, _, mut p) = prepare("poll-rehearsal");
    let root = background::root();
    let (room, deck) = crate::scene_studio::transfer::tests::install_pet_street(&root);
    p.bind_room(room, &root.join("rooms").join(room.to_string()));
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(&root))).independent();
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    load_preview(&ctx, &mut editor, 1);
    assert!(p.destinations.is_empty());
    p.open = true;
    begin(&mut p, &editor);
    let first = wait(p.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 1200
    });
    assert_eq!(first["destinations"], json!([]));
    assert_eq!(first["card"]["poll_version"], 1);
    let click =
        |p: &mut Panel, e: &mut Editor, label: &str| preload::click_in(&ctx, p, e, label, &[]);
    for label in [
        "观众投票",
        "宠物街示例",
        "关联预览场景（可选）",
        "按场景顺序关联",
        "预览投票",
        "确认上屏并开始投票",
    ] {
        assert!(p.active.as_ref().unwrap().state().snapshot["card"]["id"].is_null());
        click(&mut p, &mut editor, label);
    }
    let open = wait(p.active.as_ref().unwrap(), |s| {
        s["card"]["start_sample_48k"].is_u64()
    });
    assert_eq!(open["card"]["poll"]["inputs"], 0);
    for label in ["模拟投 2", "模拟投 2", "模拟投 1", "提前结束投票"] {
        click(&mut p, &mut editor, label);
    }
    wait(p.active.as_ref().unwrap(), |s| {
        s["card"]["last"] == "hidden"
    });
    assert_eq!(editor.ready().unwrap().id, 1);
    click(&mut p, &mut editor, "预览领先场景");
    assert!(editor.ready().is_none());
    load_preview(&ctx, &mut editor, 2);
    assert_eq!(
        p.active.as_ref().unwrap().state().snapshot["scene"]["id"],
        1
    );
    click(&mut p, &mut editor, "切到预览 · 等球的小狗  F9");
    let switched = wait(p.active.as_ref().unwrap(), |s| {
        s["scene"]["id"] == 2 && s["scene"]["pending"] == false
    });
    assert_eq!(switched["scene"]["version"], 1);
    assert!(switched["scene"]["playlist"].is_null());
    click(&mut p, &mut editor, "预览投票结果");
    assert!(p.active.as_ref().unwrap().state().snapshot["card"]["id"].is_null());
    click(&mut p, &mut editor, "确认发布投票结果");
    let result = wait(p.active.as_ref().unwrap(), |s| {
        s["card"]["poll"]["counts"].is_array() && s["card"]["start_sample_48k"].is_u64()
    });
    assert_eq!(result["card"]["poll"]["counts"], json!([1, 2, 0, 0]));
    assert_eq!(result["card"]["poll"]["inputs"], 0);
    assert_eq!(result["recording"]["state"], "recording");
    assert_eq!(result["scene"]["id"], 2);
    assert_eq!(result["destinations"], json!([]));
    thread::sleep(Duration::from_millis(650));
    stop(&mut p);
    assert_eq!(movies(&dir).len(), 1);
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"destinations":0,
        "real_chat":false,"template":"PetStreet.orange-room","operator_buttons":14,"preview_after_vote":2,"programme_after_vote":1,
        "programme_after_operator_take":2,"applied_48k":switched["scene"]["sample_48k"],"early_finish":true,"one_recording":true,
        "review_before_both_cards":true,"starts_48k":[open["card"]["start_sample_48k"],result["card"]["start_sample_48k"]],
        "aggregate":result["card"]["poll"]});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("Rehearsal {report}");
}

#[test]
#[ignore = "packaged studio worker and a recording-only Pet Street profile"]
fn pet_street_runoff_and_repeat_keep_original_scene_links() {
    let (dir, _, mut p) = prepare("poll-followup");
    let root = background::root();
    let (room, deck) = crate::scene_studio::transfer::tests::install_pet_street(&root);
    p.bind_room(room, &root.join("rooms").join(room.to_string()));
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(&root))).independent();
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    load_preview(&ctx, &mut editor, 1);
    assert!(p.destinations.is_empty());
    p.open = true;
    begin(&mut p, &editor);
    let first = wait(p.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 1200
    });
    assert_eq!(first["destinations"], json!([]));
    assert_eq!(first["card"]["poll_version"], 1);
    let click =
        |p: &mut Panel, e: &mut Editor, label: &str| preload::click_in(&ctx, p, e, label, &[]);
    for label in [
        "观众投票",
        "宠物街示例",
        "关联预览场景（可选）",
        "按场景顺序关联",
        "预览投票",
        "确认上屏并开始投票",
    ] {
        assert!(p.active.as_ref().unwrap().state().snapshot["card"]["id"].is_null());
        click(&mut p, &mut editor, label);
    }
    let open = wait(p.active.as_ref().unwrap(), |s| {
        s["card"]["start_sample_48k"].is_u64()
    });
    let mut prompt = open;
    assert_eq!(prompt["card"]["poll_continuations"], true);
    let mut ids = Vec::new();
    let mut starts = Vec::new();
    for (step, votes) in [
        ("加赛", &[2, 4][..]),
        ("重投", &[1, 2][..]),
        ("公布", &[2, 2, 1][..]),
    ] {
        assert!(!ids.contains(&prompt["card"]["id"]));
        ids.push(prompt["card"]["id"].clone());
        starts.push(prompt["card"]["start_sample_48k"].as_u64().unwrap());
        if ids.len() > 1 {
            assert_eq!(prompt["card"]["poll"]["choices"], 2);
            assert_eq!(
                prompt["card"]["poll"]["continuation"]["originals"],
                json!([2, 4])
            );
            assert_eq!(prompt["card"]["poll"]["continuation"]["round"], ids.len());
        }
        for n in votes {
            click(&mut p, &mut editor, &format!("模拟投 {n}"));
        }
        click(&mut p, &mut editor, "提前结束投票");
        wait(p.active.as_ref().unwrap(), |s| {
            s["card"]["id"].is_null() && s["card"]["last"] == "hidden"
        });
        if step == "公布" {
            break;
        }
        let (preview, confirm) = if step == "加赛" {
            ("预览并列加赛", "确认上屏并开始加赛")
        } else {
            ("预览重新投票", "确认上屏并开始重投")
        };
        click(&mut p, &mut editor, preview);
        assert!(p.active.as_ref().unwrap().state().snapshot["card"]["id"].is_null());
        click(&mut p, &mut editor, confirm);
        prompt = wait(p.active.as_ref().unwrap(), |s| {
            s["card"]["start_sample_48k"].is_u64()
        });
    }
    assert_eq!(editor.ready().unwrap().id, 1);
    click(&mut p, &mut editor, "预览领先场景");
    load_preview(&ctx, &mut editor, 4);
    assert_eq!(
        p.active.as_ref().unwrap().state().snapshot["scene"]["id"],
        1
    );
    click(&mut p, &mut editor, "预览投票结果");
    click(&mut p, &mut editor, "确认发布投票结果");
    let done = wait(p.active.as_ref().unwrap(), |s| {
        s["card"]["poll"]["counts"].is_array()
    });
    assert_eq!(done["card"]["poll"]["counts"], json!([1, 2]));
    assert_eq!(done["card"]["poll"]["inputs"], 0);
    assert_eq!(done["scene"]["version"], 0);
    assert_eq!(done["recording"]["run"], first["recording"]["run"]);
    thread::sleep(Duration::from_millis(800));
    stop(&mut p);
    assert_eq!(movies(&dir).len(), 1);
    eprintln!(
        "Studio runoff evidence {}",
        json!({"starts_48k":starts,"aggregate":done["card"]["poll"],"one_recording":true,"preview":4,"programme":1,"unique_ids":true})
    );
}

/// Drive the editor before start, then open two distinct polls from the same
/// prepared collection. The result may select a preview, never a live take.
#[test]
#[ignore = "packaged media worker and a disposable Pet Street recording"]
fn prepared_poll_collection_drives_two_reviewed_rounds() {
    let (dir, _, mut p) = prepare("poll-collection");
    let root = background::root();
    let (room, deck) = crate::scene_studio::transfer::tests::install_pet_street(&root);
    p.bind_room(room, &root.join("rooms").join(room.to_string()));
    let mut editor = Editor::with_assets(deck.clone(), Ok(ImageStore::new(&root))).independent();
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    load_preview(&ctx, &mut editor, 1);
    p.open = true;
    let click =
        |p: &mut Panel, e: &mut Editor, label: &str| preload::click_in(&ctx, p, e, label, &[]);
    for action in [
        "投票题单",
        "宠物街题单示例",
        "确认追加题单",
        "下一题",
        "题目下移",
        "上一题",
        "上一题",
    ] {
        click(&mut p, &mut editor, action);
        assert!(p.active.is_none());
        assert_eq!(editor.ready().unwrap().id, 1);
    }
    let path = dir.join("下午场.orange-polls");
    editor.poll_collection().0.fixture_export(&path);
    // Rebuild with a fresh local editor and reload the reordered file. The
    // chooser is the only part bypassed. Approval is still an actual click.
    editor = Editor::with_assets(deck, Ok(ImageStore::new(&root))).independent();
    load_preview(&ctx, &mut editor, 1);
    editor.poll_collection().0.fixture_read(&path);
    click(&mut p, &mut editor, "确认追加题单");
    assert_eq!(editor.ready().unwrap().id, 1);
    assert!(p.active.is_none());
    click(&mut p, &mut editor, "投票题单");
    begin(&mut p, &editor);
    let start = wait(p.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 1200
    });
    assert_eq!(start["destinations"], json!([]));
    let mut starts = vec![];
    let mut summaries = vec![];
    let mut prompts = vec![];
    click(&mut p, &mut editor, "观众投票");
    for (round, (voted, expected_scene, expected_options)) in
        [(2, 2, 4), (3, 4, 3)].into_iter().enumerate()
    {
        click(&mut p, &mut editor, "从题单选题…");
        if round > 0 {
            click(&mut p, &mut editor, "下一题");
        }
        for action in ["填入本轮草稿", "预览投票", "确认上屏并开始投票"] {
            assert!(p.active.as_ref().unwrap().state().snapshot["card"]["id"].is_null());
            click(&mut p, &mut editor, action);
        }
        let prompt = wait(p.active.as_ref().unwrap(), |s| {
            s["card"]["start_sample_48k"].is_u64()
                && s["card"]["id"]
                    .as_str()
                    .is_some_and(|id| !prompts.iter().any(|s: &String| s == id))
        });
        assert_eq!(prompt["card"]["poll"]["choices"], expected_options);
        assert_eq!(prompt["card"]["poll"]["inputs"], 0);
        assert!(prompt["card"]["poll"]["counts"].is_null());
        assert_eq!(prompt["recording"]["run"], start["recording"]["run"]);
        assert_eq!(prompt["scene"]["id"], 1);
        starts.push(prompt["card"]["start_sample_48k"].as_u64().unwrap());
        prompts.push(prompt["card"]["id"].as_str().unwrap().to_owned());
        click(&mut p, &mut editor, &format!("模拟投 {voted}"));
        thread::sleep(Duration::from_millis(700));
        click(&mut p, &mut editor, "提前结束投票");
        wait(p.active.as_ref().unwrap(), |s| {
            s["card"]["id"].is_null() && s["card"]["last"] == "hidden"
        });
        click(&mut p, &mut editor, "预览领先场景");
        load_preview(&ctx, &mut editor, expected_scene);
        let snapshot = p.active.as_ref().unwrap().state().snapshot;
        assert_eq!(snapshot["scene"]["id"], 1);
        assert_eq!(snapshot["scene"]["version"], 0);
        summaries.push(json!({"choices":expected_options,"vote":voted,"preview":expected_scene}));
        if round == 0 {
            click(&mut p, &mut editor, "结束本轮并返回编辑");
        } else {
            click(&mut p, &mut editor, "预览投票结果");
            assert!(p.active.as_ref().unwrap().state().snapshot["card"]["id"].is_null());
            click(&mut p, &mut editor, "确认发布投票结果");
            let output = wait(p.active.as_ref().unwrap(), |s| {
                s["card"]["poll"]["counts"].is_array() && s["card"]["start_sample_48k"].is_u64()
            });
            assert_eq!(output["card"]["poll"]["counts"], json!([0, 0, 1]));
            starts.push(output["card"]["start_sample_48k"].as_u64().unwrap());
            thread::sleep(Duration::from_millis(800));
        }
    }
    stop(&mut p);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let movie = orange_program::recording::recovery::inspect(&files[0]).unwrap();
    assert!(movie.indexed && movie.frames > 65);
    assert!(starts.windows(2).all(|s| s[0] < s[1]));
    println!(
        "Poll collection evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),
        "starts_48k":starts,"rounds":summaries,"programme":1,"frames":movie.frames,"recording_runs":1,
        "last_counts":[0,0,1],"destinations":0,"explicit_review":true,"reopened_file":true})
    );
}

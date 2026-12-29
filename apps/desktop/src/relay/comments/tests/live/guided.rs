//! Full-screen room without a provider route. Reopen the material panel
//! during review and require an exact notebook match before approval.
use super::*;

fn press(panel: &mut Panel, ctx: &egui::Context, run: &Session, catalog: &Catalog, label: &str) {
    let action = crate::relay::live_tests::click(label, |events| {
        let snapshot = run.snapshot();
        panel.poll(Some(&snapshot), catalog);
        let mut op = None;
        let output = ctx.run(
            egui::RawInput {
                focused: true,
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1040., 1800.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    op = panel.materials(ui, &snapshot, "", true).1;
                });
            },
        );
        (output, op)
    });
    if let Some(action) = action {
        run.send(action).unwrap();
    }
}

#[test]
#[ignore = "isolated Windows room, packaged avatar and offline Mandarin speech"]
fn room_guided_reply_survives_a_matching_desk_and_rejects_an_edited_notebook() {
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(path("LOCALAPPDATA"), home);
    let actor = "orange-duck";
    let dir = home.join("room-guided");
    std::fs::create_dir(&dir).unwrap();
    let manager = crate::relay::live_tests::manager();
    let id = crate::secrets::token().unwrap();
    let catalog = Catalog {
        cards: vec![Card {
            kind: Type::Product,
            code: "cup".into(),
            title: "试播杯".into(),
            facts: "试播杯是橙色的，容量三百毫升。".into(),
            script: LINE.into(),
            approved: true,
            ..Default::default()
        }],
    };
    let asset = orange_avatar::Asset::Builtin { id: actor.into() };
    let speaker = Box::new(NativeStart {
        asset: asset.clone(),
        name: "小橘".into(),
        opening: String::new(),
        rundown: orange_program::rundown::Rundown {
            review_answers: false,
            insert_wait_secs: 180,
            materials: catalog.clone(),
            ..Default::default()
        },
    });
    let source = StartSource::Actor(speaker);
    let session = orange_sessions::Launch {
        id: id.clone(),
        room_id: 1,
        revision: 1,
        title: "Audience".into(),
        actor_key: actor.into(),
    };
    let recording: Recording = serde_json::from_value(
        json!({"directory":dir,"canvas":"landscape","container":"mp4","segment_seconds":120}),
    )
    .unwrap();
    manager
        .start(
            vec![],
            source,
            Some(session),
            Some(recording),
            Some(Mix::default()),
            None,
        )
        .unwrap()
        .unwrap();
    let mut run = Session(&manager, id.clone());
    let initial = run.wait(|s| {
        s.selection_revision().is_some() && s.recording["duration_ms"].as_u64().unwrap_or(0) > 1000
    });
    assert!(initial.destinations.is_empty());
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut p = Panel::new(&manager);
    for label in ["指定资料问答", "商品 · cup · 试播杯", "按资料人工拟答"] {
        press(&mut p, &ctx, &run, &catalog, label);
    }
    let draft = run.wait(|s| s.cue["state"] == "awaiting_review");
    assert!(draft.cue["guide"].is_object() && draft.cue["comment"].is_null());
    p.close();
    let mut changed = catalog.clone();
    changed.cards[0].facts.push_str("private-edit");
    p.poll(Some(&draft), &changed);
    let mut blocked = false;
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let (open, action) = p.materials(ui, &draft, "", true);
            blocked = open
                && action.is_none()
                && p.active.as_ref().unwrap().catalog_changed
                && !p.answer_editor(ui, &draft, &mut String::new());
        });
    });
    assert!(blocked);
    assert!(
        run.send(Action::Review(
            draft.cue["generation"].as_u64().unwrap(),
            Some("private-unbound".into())
        ))
        .is_err()
    );
    p.close();
    for label in ["填入话术", "批准资料答复并播报"] {
        press(&mut p, &ctx, &run, &catalog, label);
    }
    let done = run.wait(|s| s.cue["state"] == "finished");
    assert_eq!(done.cue["utterance"], LINE);
    assert_eq!(done.dialogue_memory["turns"], 0);
    let start = done.cue["start_sample_48k"].as_u64().unwrap();
    thread::sleep(Duration::from_millis(550));
    run.send(Action::Stop).unwrap();
    run.1.clear();
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let audio = peaks(&files[0], 0, 0, start - 9600, start);
    let log = orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &id).unwrap();
    assert_eq!(
        log.events
            .iter()
            .filter(|e| e.2 == "material_question")
            .count(),
        1
    );
    assert!(log.outputs.is_empty() && log.answers.is_empty() && log.lost == 0);
    eprintln!(
        "Guided room evidence {}",
        json!({"destinations":0,"memory_turns":0,"matched_after_reopen":true,
        "changed_notebook_blocked":true,"unbound_approval_denied":true,"approved_sample":start,"audio":audio})
    );
}

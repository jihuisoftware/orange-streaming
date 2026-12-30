//! Bind a real room's two scene visits to a local copy of a rundown.
//! No prompter action has a media-worker command.
use super::*;
use crate::production::{
    prompter::Panel,
    tests::{board::verify, finish, movies},
};
use orange_program::{
    rundown::{Kind, Rundown, Segment},
    scene::Scene,
};

#[test]
#[ignore = "Windows room, packaged worker, two loopback receivers and MP4"]
fn windows_room_prompt_reads_a_local_copy_and_waits_for_the_take() {
    let dir = path("ORANGE_OUTPUT_TEST_HOME").join("room-prompt");
    std::fs::create_dir(&dir).unwrap();
    let manager = manager();
    let mut red = Scene::new(1, "Red".into());
    red.background = [218, 21, 30];
    let mut blue = Scene::new(2, "Blue".into());
    blue.background = [24, 41, 213];
    let layouts = [red, blue];
    let (mut session, mut sinks, before) =
        local_scene(&manager, &dir, 1, 1, layouts[0].clone(), true);
    let text = Rundown {
        items: vec![Segment {
            kind: Kind::Product,
            title: "private title".into(),
            text: "Private second line".into(),
            gestures: vec![],
        }],
        ..Default::default()
    };
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut p = Panel::default();
    let mut draw = |events, s: &Snapshot| {
        ctx.run(
            egui::RawInput {
                events,
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 920.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    p.button(ui);
                    p.show(
                        ctx,
                        1,
                        &layouts,
                        Some(("Private first line", &text)),
                        s.prompt_feed(),
                    );
                });
            },
        )
    };
    for label in [
        "提词器",
        "取用本房间节目单",
        "进入提词",
        "未关联",
        "#1 · Red",
        "下一段",
        "未关联",
        "#2 · Blue",
        "跟随切场",
    ] {
        let _ = click(label, |events| (draw(events, &before), None::<()>));
    }
    let seen = |frame: egui::FullOutput, expected: &str| {
        frame.shapes.iter().any(|item|matches!(&item.shape,egui::Shape::Text(t)
        if t.galley.text()==expected && t.visual_bounding_rect().intersect(item.clip_rect).is_positive()))
    };
    assert!(seen(draw(vec![], &before), "Private first line"));
    let snapshot = session.snapshot();
    assert_eq!(snapshot.scene["version"], 0);
    session
        .send(Action::TakeScene(0, layouts[1].clone(), Default::default()))
        .unwrap();
    let after = session.wait(|s| s.scene["version"] == 1 && s.scene["pending"] == false);
    assert!(seen(draw(vec![], &after), "Private second line"));
    let cut = after.scene["sample_48k"].as_u64().unwrap();
    let end = session.wait(|s| s.recording["duration_ms"].as_u64().unwrap_or(0) > cut / 48 + 1150);
    for i in 0..2 {
        assert_eq!(
            end.destinations[i].connection,
            before.destinations[i].connection
        );
    }
    assert_eq!(before.recording["run"], end.recording["run"]);
    let status = super::super::request(
        manager.address,
        &manager.token,
        json!({"command":"snapshot","preview":false}),
    )
    .unwrap()
    .unwrap();
    session.send(Action::Stop).unwrap();
    for sink in &mut sinks {
        finish(sink);
    }
    let mut log = vec![];
    orange_sessions::export(
        &orange_sessions::user_data().unwrap(),
        1,
        &session.1,
        &mut log,
    )
    .unwrap();
    assert!(!String::from_utf8(log).unwrap().contains("Private"));
    session.1.clear();
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |i: usize| {
        status["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
    };
    eprintln!(
        "Room prompter evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"cut_48k":cut,"script_copied":true,"connections_kept":true,"clean_export":true,
        "recording":verify(&files[0],0,cut,None),"wide":verify(&dir.join("one.flv"),origin(0),cut,None),"tall":verify(&dir.join("two.flv"),origin(1),cut,None)})
    );
}

//! Synthetic provider events enter the same feed receiver used by both
//! platform adapters. No account or public channel is involved.
mod graphics;
mod guided;
use super::super::{Panel, Snapshot};
use crate::{
    production::tests::{finish, listen, movies, path},
    relay::{
        Action, Canvas, Manager, Mix, NativeStart, Platform, Recording, Scene, StartSource, Target,
        live_tests::{Session, peaks, port},
        request,
    },
};
use eframe::egui::{self, Event};
use orange_program::{
    materials::{Card, Catalog, Type},
    scene::Input,
};
use orange_youtube::Event as Message;
use serde_json::{Value, json};
use std::{
    thread,
    time::{Duration, Instant},
};

const LINE: &str = "谢谢提问。这款试播杯有橙色的杯身，容量是三百毫升。";
fn text(id: &str) -> Message {
    Message::Text {
        id: id.into(),
        author_id: "private-viewer-key".into(),
        author: "private-user".into(),
        text: "private-question 这款试播杯有什么特点".into(),
        at: chrono::Utc::now(),
    }
}

struct Desk {
    ctx: egui::Context,
    panel: Panel,
    catalog: Catalog,
    draft: String,
    editor: Option<crate::relay::scenes::Editor>,
    cards: Option<(crate::room::RoomStore, crate::production::card_deck::Panel)>,
}
impl Desk {
    fn draw(&mut self, run: &Session, input: Vec<Event>) -> (egui::FullOutput, Option<Action>) {
        let snap = run.snapshot();
        self.panel.poll(Some(&snap), &self.catalog);
        let mut action = None;
        let out = self.ctx.run(
            egui::RawInput {
                focused: true,
                events: input,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1350., 2100.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    self.panel.show(ui, &snap, true, None);
                    if let Some(editor) = &mut self.editor {
                        editor.poll_collection().0.sync_cards(
                            self.cards
                                .as_ref()
                                .map_or(&[][..], |(_, p)| p.saved_cards()),
                        );
                        self.panel.graphics(ui, &snap, editor);
                        if let Some((store, panel)) = &mut self.cards {
                            self.panel.card_deck(ui, &snap, store, panel);
                        }
                    }
                    if snap.cue["state"] == "awaiting_review" {
                        action = self.panel.review(
                            ui,
                            &snap,
                            snap.cue["generation"].as_u64().unwrap(),
                            false,
                            &mut self.draft,
                        );
                    }
                });
            },
        );
        (out, action)
    }
    fn click(&mut self, run: &Session, label: &str) -> Option<Action> {
        crate::relay::live_tests::click(label, |input| self.draw(run, input))
    }
    fn waiting(&mut self, run: &Session, number: u64) -> Snapshot {
        let s = run
            .wait(|s| s.cue["state"] == "awaiting_review" && s.cue["comment"]["number"] == number);
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            self.panel.poll(Some(&s), &self.catalog);
            if self
                .panel
                .active
                .as_ref()
                .unwrap()
                .control
                .accepted
                .is_some_and(|(n, g)| n == number && s.cue["generation"] == g)
            {
                break;
            }
            assert!(
                Instant::now() < until,
                "no matching selection acknowledgement"
            );
            thread::sleep(Duration::from_millis(8));
        }
        self.draft = s.cue["draft"].as_str().unwrap().into();
        assert_eq!(s.cue["comment"]["room_output"], true);
        s
    }
    fn can_approve(&mut self, s: &Snapshot) -> bool {
        let mut can = false;
        let _ = self.ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                can = self.panel.answer_editor(ui, s, &mut self.draft);
            });
        });
        can
    }
    fn feed(&mut self, n: usize, model: &str) -> Box<dyn Fn(Message)> {
        self.panel
            .active
            .as_mut()
            .unwrap()
            .desk
            .fixture_channel(n, model)
    }
}
fn exercise(model: Option<&str>, ordinary: bool) -> Value {
    exercise_inner(model, ordinary, false)
}

#[test]
#[ignore = "local draft fixture, packaged Windows room, synthetic comments, speech and FFmpeg"]
fn operator_takes_pending_model_draft_without_losing_the_selection() {
    use crate::production::chat::draft_fixture;
    let result = exercise_inner(Some(draft_fixture::MODEL), false, true);
    eprintln!("Room draft recovery evidence {result}");
}

fn exercise_inner(model: Option<&str>, ordinary: bool, take: bool) -> Value {
    use crate::production::chat::draft_fixture;
    let fixture = take.then(|| draft_fixture::Server::start(true));
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(path("LOCALAPPDATA"), home);
    let is_model = model.is_some();
    let actor = if ordinary {
        "ordinary"
    } else if is_model {
        "studio-fox"
    } else {
        "orange-duck"
    };
    let dir = home.join(format!("comments-{actor}"));
    std::fs::create_dir(&dir).unwrap();
    let manager = Manager {
        executable: path("ORANGE_TEST_MEDIA_WORKER"),
        input: "127.0.0.1:0".parse().unwrap(),
        address: port(),
        token: crate::secrets::token().unwrap(),
        ingest_key: "local".into(),
    };
    let model = model.unwrap_or("");
    if is_model && !take {
        crate::production::host::RoomModel::for_room(model).warm_test(model);
    }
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
    let source = if ordinary {
        let mut scene = Scene::new(1, "No presenter".into());
        scene.add(Input::Pattern).unwrap();
        StartSource::Scene(scene, None)
    } else if is_model {
        let mut scene = Scene::new(1, "Fixture".into());
        scene.add(Input::Pattern).unwrap();
        scene
            .add(Input::Avatar {
                digest: asset.content_digest().unwrap().into(),
            })
            .unwrap();
        StartSource::Scene(scene, Some(speaker))
    } else {
        StartSource::Actor(speaker)
    };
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
    let mut sinks = vec![];
    let mut targets = vec![];
    for (i, (name, platform, canvas)) in [
        ("one", Platform::Youtube, Canvas::Landscape),
        ("two", Platform::Twitch, Canvas::Portrait),
    ]
    .into_iter()
    .enumerate()
    {
        if ordinary && i == 0 {
            continue;
        }
        let canvas = if ordinary { Canvas::Landscape } else { canvas };
        let address = port().to_string();
        sinks.push(listen(&dir, &address, name));
        targets.push((
            format!("output-{}", i + 1),
            Target {
                trust_anchor: None,
                combined: String::new(),
                canvas,
                platform,
                server: format!("rtmp://{address}/live"),
                key: "studio-check".into(),
            },
        ));
    }
    manager
        .start(
            targets,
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
        (ordinary || s.selection_revision().is_some())
            && s.destinations.len() == if ordinary { 1 } else { 2 }
            && s.destinations.iter().all(|d| d.current(0).is_some())
            && s.recording["duration_ms"].as_u64().unwrap_or(0) > 1050
    });
    let links = initial
        .destinations
        .iter()
        .map(|d| d.connection)
        .collect::<Vec<_>>();
    let mut desk = Desk {
        ctx: egui::Context::default(),
        panel: Panel::new(&manager),
        catalog: catalog.clone(),
        draft: String::new(),
        editor: None,
        cards: None,
    };
    desk.ctx.style_mut(|style| style.animation_time = 0.);
    desk.panel.poll(Some(&initial), &catalog);
    if ordinary {
        assert_eq!(initial.destinations[0].destination, "output-2");
        assert!(initial.selection_revision().is_none() && initial.manual_answer_version.is_none());
        let stream = desk.feed(2, model);
        stream(text("one"));
        stream(text("one"));
        desk.click(&run, "观众评论 · 1 条");
        desk.click(&run, "加入候选");
        desk.click(&run, "只看候选");
        let labels = |desk: &mut Desk| {
            desk.draw(&run, vec![])
                .0
                .shapes
                .into_iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = s.shape {
                        Some(t.galley.job.text.clone())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        let held = labels(&mut desk);
        assert!(held.iter().any(|v| v.contains("候选第 1 位")));
        assert!(!held.iter().any(|v| v == "人工拟答"));
        stream(Message::Remove("one".into()));
        assert!(
            !labels(&mut desk)
                .iter()
                .any(|v| v.contains("private-question"))
        );
        desk.click(&run, "只看候选");
        stream(text("moderate"));
        desk.click(&run, "屏蔽此观众…");
        desk.click(&run, "取消屏蔽操作");
        assert!(
            labels(&mut desk)
                .iter()
                .any(|v| v.contains("private-question"))
        );
        desk.click(&run, "屏蔽此观众…");
        desk.click(&run, "确认本地屏蔽");
        stream(text("blocked"));
        assert!(
            !labels(&mut desk)
                .iter()
                .any(|v| v.contains("private-question"))
        );
        desk.click(&run, "本地屏蔽 · 1 个账号");
        let blocked = labels(&mut desk);
        assert!(blocked.iter().any(|v| v.contains("已拦截 1 条")));
        assert!(!blocked.iter().any(|v| v.contains("private-user")));
        desk.click(&run, "解除屏蔽 #2");
        stream(text("blocked"));
        assert!(
            !labels(&mut desk)
                .iter()
                .any(|v| v.contains("private-question"))
        );
        stream(text("after-unmute"));
        assert!(
            labels(&mut desk)
                .iter()
                .any(|v| v.contains("private-question"))
        );
        let after = run.wait(|s| s.recording["duration_ms"].as_u64().unwrap_or(0) > 2150);
        assert_eq!(after.destinations[0].connection, links[0]);
        run.send(Action::Stop).unwrap();
        run.1.clear();
        finish(&mut sinks[0]);
        assert_eq!(movies(&dir).len(), 1);
        let log = orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &id).unwrap();
        assert!(log.answers.is_empty() && log.recordings[0].complete);
        return json!({"single_output":2,"local_mute":true,"replay_rejected":true,"new_question_after_unmute":true,"shortlisted":true,"duplicate_filtered":true,"removed":true,
            "no_presenter":true,"no_model":true,"recording_complete":true,"connection_kept":true});
    }
    let youtube = desk.feed(1, model);
    let twitch = desk.feed(2, model);
    youtube(text("same"));
    youtube(text("same"));
    desk.click(&run, "观众评论 · 1 条");
    desk.click(&run, "人工拟答");
    let draft = desk.waiting(&run, 1);
    assert_eq!(draft.cue["comment"]["target"], 1);
    assert!(desk.can_approve(&draft));
    let mut spectator = Panel::new(&manager);
    spectator.poll(Some(&draft), &Catalog::default());
    assert!(spectator.active.as_ref().unwrap().catalog_changed);
    let _ = desk.ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            assert!(!spectator.answer_editor(ui, &draft, &mut String::new()));
        });
    });
    drop(spectator);
    twitch(text("same"));
    youtube(Message::Remove("same".into()));
    desk.panel.poll(Some(&draft), &catalog);
    assert!(!desk.can_approve(&draft));
    let removed = run.wait(|s| s.cue["state"] == "cancelled" && s.cue["silenced"] == true);
    let receipt = &removed.room_comments["watch"]["stop"];
    assert_eq!(receipt["number"], 1);
    assert_eq!(receipt["reason"], "withdrawn");
    assert_eq!(receipt["sample_48k"], removed.cue["silenced_sample_48k"]);
    desk.click(&run, "指定资料…");
    desk.click(&run, "商品 · cup · 试播杯");
    desk.click(
        &run,
        if is_model {
            "按指定资料生成待审回答"
        } else {
            "按指定资料人工拟答"
        },
    );
    if let Some(server) = &fixture {
        server.wait();
        let pending = run.wait(|s| s.cue["state"] == "thinking" && s.cue["draft_control"] == true);
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            desk.panel.poll(Some(&pending), &catalog);
            if desk
                .panel
                .active
                .as_ref()
                .unwrap()
                .control
                .accepted
                .is_some_and(|(n, g)| n == 2 && pending.cue["generation"] == g)
            {
                break;
            }
            assert!(Instant::now() < until);
            thread::sleep(Duration::from_millis(10));
        }
        let wrong = json!({"command":"take_draft","generation":pending.cue["generation"].as_u64().unwrap()+1,
            "comment":pending.cue["comment"]});
        assert!(!desk.panel.active.as_mut().unwrap().control.send(wrong));
        desk.click(&run, "停止生成，转人工拟答");
    }
    let mut second = desk.waiting(&run, 2);
    if take {
        assert_eq!(second.cue["draft_recovery"], "operator");
        assert_eq!(second.cue["draft"], "");
        assert!(!second.cue.to_string().contains("late-fixture-answer"));
    }
    assert_eq!(second.cue["comment"]["target"], 2);
    assert_eq!(second.cue["picked_slots"], json!([0]));
    assert_eq!(second.cue["manual"] == true, !is_model);
    if is_model {
        assert_eq!(second.cue["material_refs"], json!(["cup"]));
    }
    assert!(desk.can_approve(&second));
    assert!(
        desk.panel
            .active
            .as_mut()
            .unwrap()
            .control
            .send(json!({"command":"withdraw_comment","number":1}))
    );
    assert!(desk.can_approve(&second));
    let lane = second
        .destinations
        .iter_mut()
        .find(|d| d.destination == "output-2")
        .unwrap();
    lane.connection += 1;
    assert!(!desk.can_approve(&second));
    desk.click(
        &run,
        if is_model && !take {
            "替换为话术"
        } else {
            "填入话术"
        },
    );
    assert_eq!(desk.draft, LINE);
    let until = Instant::now() + Duration::from_millis(5500);
    while Instant::now() < until {
        let snapshot = run.snapshot();
        desk.panel.poll(Some(&snapshot), &catalog);
        assert_eq!(snapshot.cue["state"], "awaiting_review");
        thread::sleep(Duration::from_millis(80));
    }
    let before = run.snapshot();
    assert_eq!(before.room_comments["watch"]["active"]["number"], 2);
    assert_eq!(before.cue["state"], "awaiting_review");
    let end = before.mix["input_mute"]["through_48k"].as_u64().unwrap();
    let cmd = desk.click(&run, "批准并播出").unwrap();
    run.send(cmd).unwrap();
    // The room operator remains present through the last spoken block.
    // A separate unattended fixture intentionally withholds these polls.
    let deadline = Instant::now() + Duration::from_secs(30);
    let done = loop {
        let snapshot = run.snapshot();
        desk.panel.poll(Some(&snapshot), &catalog);
        if snapshot.cue["state"] == "finished" {
            break snapshot;
        }
        assert!(
            Instant::now() < deadline
                && snapshot.cue["state"] != "cancelled"
                && snapshot.cue["state"] != "failed",
            "answer did not finish: {} / {}",
            snapshot.cue["state"],
            snapshot.room_comments["watch"]
        );
        thread::sleep(Duration::from_millis(60));
    };
    let answer = done.cue["start_sample_48k"].as_u64().unwrap();
    assert_eq!(done.dialogue_memory["turns"], 0);
    assert_eq!(done.cue["utterance"], LINE);
    assert_eq!(
        links,
        done.destinations
            .iter()
            .map(|d| d.connection)
            .collect::<Vec<_>>()
    );
    let raw = request(
        manager.address,
        &manager.token,
        json!({"command":"snapshot"}),
    )
    .unwrap()
    .unwrap();
    let origin = |n: usize| raw["destinations"][n]["source_origin_ms"].as_u64().unwrap() * 48;
    desk.panel.close();
    desk.panel.poll(Some(&done), &catalog);
    let fresh = desk.feed(1, model);
    fresh(text("new"));
    desk.click(&run, "人工拟答");
    let last = desk.waiting(&run, 3);
    assert_eq!(last.cue["comment"]["target"], 1);
    desk.panel.close();
    let closed = run.wait(|s| s.cue["state"] == "cancelled" && s.cue["silenced"] == true);
    assert_eq!(closed.room_comments["watch"]["stop"]["number"], 3);
    assert_eq!(closed.room_comments["watch"]["stop"]["reason"], "withdrawn");
    desk.panel.poll(Some(&closed), &catalog);
    let again = desk.feed(1, model);
    again(text("disconnect"));
    desk.click(&run, "人工拟答");
    let fourth = desk.waiting(&run, 4);
    assert_eq!(fourth.cue["comment"]["target"], 1);
    let healthy = |s: &Snapshot| {
        s.destinations
            .iter()
            .find(|d| d.destination == "output-2")
            .unwrap()
            .connection
    };
    run.send(Action::Toggle("output-1".into(), false)).unwrap();
    // No desk poll until the worker detects that the selected connection is gone.
    let detached = run.wait(|s| {
        s.cue["state"] == "cancelled"
            && s.destinations
                .iter()
                .any(|d| !d.enabled && d.destination == "output-1")
    });
    assert_eq!(healthy(&detached), healthy(&initial));
    assert!(
        detached
            .destinations
            .iter()
            .any(|d| d.destination == "output-2" && d.current(0).is_some())
    );
    desk.panel.poll(Some(&detached), &catalog);
    assert!(!desk.can_approve(&fourth));
    desk.panel.close();
    run.send(Action::Stop).unwrap();
    run.1.clear();
    for sink in &mut sinks {
        finish(sink);
    }
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let start = end - 48000;
    let outputs = [
        peaks(&dir.join("one.flv"), origin(0), start, end, answer),
        peaks(&dir.join("two.flv"), origin(1), start, end, answer),
        peaks(&files[0], 0, start, end, answer),
    ];
    let db = orange_sessions::user_data().unwrap();
    let log = orange_sessions::record(&db, 1, &id).unwrap();
    assert_eq!(log.lost, 0);
    let rows=log.answers.iter().rev().map(|r|json!({"number":r.number,"destination":r.destination,"manual":r.manual,"state":r.state,"picks":r.picked_slots})).collect::<Vec<_>>();
    assert_eq!(rows.len(), 4);
    let answered = log.answers.iter().find(|a| a.number == 2).unwrap();
    assert_eq!(
        answered.recovery,
        take.then_some(orange_sessions::DraftRecovery::Operator)
    );
    assert_eq!(rows[3]["state"], "cancelled");
    assert_eq!(rows[3]["destination"], "output-1");
    assert_eq!(rows[0]["state"], "cancelled");
    assert_eq!(
        rows[1],
        json!({"number":2,"destination":"output-2","manual":!is_model,"state":"finished","picks":[0]})
    );
    assert_eq!(rows[2]["state"], "cancelled");
    assert_eq!(
        log.answers[2].programme.unwrap().start_sample_48k,
        answer as i64
    );
    let mut bytes = vec![];
    orange_sessions::export(&db, 1, &id, &mut bytes).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(
        [
            "private-",
            "viewer-key",
            "private-question",
            LINE,
            "studio-check",
            "127.0.0.1"
        ]
        .iter()
        .all(|word| !text.contains(word))
    );
    if let Some(server) = fixture {
        server.wait();
        assert!(text.contains("model_to_operator") && !text.contains("late-fixture-answer"));
    }
    json!({"actor":actor,"model":is_model,"manual_takeover":take,"outputs":outputs,"receipts":rows,"answer_48k":answer,
        "duplicate_filtered":true,"late_removal_safe":true,"withdrawn":true,"other_link_blocked":true,"reconnected_desk":true,"catalog_checked":true,
        "no_conversation_memory":true,"redacted":true,"connections_kept_through_reply":true,"disabled_lane_cancelled":true,"healthy_lane_kept":true,"other_desk_blocked":true})
}
#[test]
#[ignore = "isolated Windows room, installed Mandarin voice, two local receivers and synthetic comments"]
fn room_comments_manual_approval_and_withdrawal() {
    eprintln!("Room comments evidence {}", exercise(None, false));
}
#[test]
#[ignore = "isolated Windows room, local Ollama and Mandarin voice, two local receivers and synthetic comments"]
fn room_comments_model_review_and_materials() {
    let model = std::env::var("ORANGE_TEST_NATIVE_MODEL").unwrap();
    eprintln!("Room comments evidence {}", exercise(Some(&model), false));
}
#[test]
#[ignore = "isolated Windows room with a single loopback output and a synthetic chat feed"]
fn room_comments_only_second_destination_without_a_presenter() {
    eprintln!("Ordinary room evidence {}", exercise(None, true));
}

//! A silent, visual-only presenter answers one exact word. Decode the
//! character region separately from the text on both RTMP canvases.
use super::*;
use crate::production::tests::{
    begin, destination, finish, listen, movies, path, prepare, stop, wait,
};
use crate::relay::scenes::Editor;
use orange_program::{
    canvas::Canvas,
    scene::{ImageStore, Input, Rect},
};
use std::{net::TcpListener, path::Path, process::Command};

fn inspect(file: &Path, tall: bool, origin: u64, sample: u64) -> Value {
    let (w, h) = if tall { (180, 320) } else { (320, 180) };
    let decoded =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-v", "error", "-nostdin", "-xerror", "-i"])
            .arg(file)
            .args([
                "-an",
                "-vf",
                &format!("scale={w}:{h}:flags=area"),
                "-pix_fmt",
                "rgb24",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "-",
            ])
            .output()
            .unwrap();
    assert!(decoded.status.success());
    let stride = w * h * 3;
    let frames = decoded.stdout.as_chunks::<3>().0;
    let at = |time: u64| {
        let i = ((time - origin) / 1920) as usize;
        &frames[i * w * h..(i + 1) * w * h]
    };
    let base = at(sample - 19200);
    let during = at(sample + 28800);
    let after = at(sample + 86400);
    let changed = |frame: &[[u8; 3]], start: usize, end: usize| {
        let from = start * w * h / 100;
        let to = end * w * h / 100;
        base[from..to]
            .iter()
            .zip(&frame[from..to])
            .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 65))
            .count()
    };
    let wing = changed(during, 0, 50);
    let back = changed(after, 0, 50);
    let text = changed(after, 52, 90);
    assert!(
        wing > 20 && wing > back + 10 && text > 30,
        "wing {wing} after {back} card {text}"
    );
    json!({"portrait":tall,"frames":decoded.stdout.len()/stride,"gesture_changed_pixels":wing,"after_changed_pixels":back,"card_pixels":text})
}

fn presenter(dir: &Path, actor: &str) -> Editor {
    let asset = orange_avatar::Asset::Builtin { id: actor.into() };
    let mut deck = orange_program::scene::Deck::default();
    let scene = &mut deck.scenes[0];
    scene.layers.clear();
    scene.tone = false;
    scene.background = [6, 7, 9];
    scene
        .add(Input::Avatar {
            digest: asset.content_digest().unwrap().into(),
        })
        .unwrap();
    let bounds = Rect {
        x: 100,
        y: 0,
        w: 800,
        h: 500,
    };
    scene.layers[0].landscape.bounds = bounds;
    scene.layers[0].portrait.bounds = bounds;
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(dir))).independent();
    editor.select_actor(&asset, "Host");
    // Render the real editor preview before asking for the launch review.
    // Its renderer is discovered beside this test binary, as in the app.
    let ctx = egui::Context::default();
    let until = Instant::now() + Duration::from_secs(15);
    while editor.ready().is_none() {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1420., 1550.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    editor.edit(ui, |_| panic!("unexpected scene edit"))
                });
            },
        );
        assert!(
            Instant::now() < until,
            "preview unavailable, check the adjacent avatar worker"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
    editor
}

#[test]
#[ignore = "packaged workers, local RTMP listener, simulated viewer and VRM"]
fn keyword_blink_on_a_vrm_finishes_once_while_the_ticker_keeps_moving() {
    let (dir, _, mut panel) = prepare("keyword-vrm");
    let editor = presenter(&dir, "seed-san");
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .to_string();
    let mut target = destination(&addr, Canvas::Landscape);
    target.platform = Platform::Youtube;
    panel.destinations = vec![target];
    let mut wide = listen(&dir, &addr, "wide");
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        Stamp::read(s).is_some()
            && connection(s, 1).is_some()
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1600
    });
    assert!(Presenter::read(&initial).is_some_and(|p| p.blink));
    let desk = &mut panel.chat;
    let _feed = connect(desk, 1);
    desk.sources.get_mut(&1).unwrap().reading = true;
    let library = cards();
    let mut sel = select(&library);
    sel.reactions.insert(library.rows()[1].0, Action::Blink);
    approve(desk, &initial, &sel, &library);
    accept(desk, 1, message("blink-word", "blink-author", "豆豆"));
    let started = output::pump(desk, run, |s| s["card"]["start_sample_48k"].is_u64());
    let at = started["card"]["start_sample_48k"].as_u64().unwrap();
    assert_eq!(started["card"]["ticker"], "left");
    let done = output::pump(desk, run, |s| {
        s["mix"]["input_mute"]["through_48k"].as_u64().unwrap_or(0) > at + 62400
    });
    let last = &done["gesture"]["last"];
    assert_eq!(last["action"], "blink");
    assert_eq!(last["phase"], "completed");
    assert_eq!(last["sample_48k"], at);
    assert_eq!(last["end_48k"], at + 9600);
    assert!(last["rendered_48k"].is_u64());
    assert_eq!(
        done["gesture"]["revision"],
        initial["gesture"]["revision"].as_u64().unwrap() + 1
    );
    assert_eq!(done["card"]["id"], started["card"]["id"]);
    assert_eq!(connection(&initial, 1), connection(&done, 1));
    stop(&mut panel);
    finish(&mut wide);
    assert_eq!(movies(&dir).len(), 1);
    println!(
        "Keyword VRM evidence {}",
        json!({"action":last,"card_start":at,"ticker":"left","connections_preserved":true})
    );
}

#[test]
#[ignore = "packaged media and avatar workers, local receivers, simulated viewer and FFmpeg"]
fn keyword_reaction_on_both_canvases_leaves_the_approved_card_on_screen() {
    let (dir, _, mut panel) = prepare("keyword-duck");
    let editor = presenter(&dir, "orange-duck");
    let sockets = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = sockets
        .each_ref()
        .map(|s| s.local_addr().unwrap().to_string());
    drop(sockets);
    let mut left = destination(&a, Canvas::Landscape);
    left.platform = Platform::Youtube;
    panel.destinations = vec![left, destination(&b, Canvas::Portrait)];
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        Stamp::read(s).is_some()
            && connection(s, 1).is_some()
            && connection(s, 2).is_some()
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1500
    });
    assert!(
        Presenter::read(&initial).is_some(),
        "gesture {} host {} handoff {}",
        initial["gesture"],
        initial["scene"]["host_present"],
        initial["handoff"]
    );
    let desk = &mut panel.chat;
    let _feed = connect(desk, 1);
    desk.sources.get_mut(&1).unwrap().reading = true;
    let library = cards();
    let mut sel = select(&library);
    sel.aliases.insert(library.rows()[0].0, "小橘".into());
    sel.reactions.insert(library.rows()[0].0, Action::Greet);
    let pin = Pin {
        row: RowId {
            target: 1,
            serial: 0,
        },
        link: connection(&initial, 1).unwrap(),
    };
    let mut forged = Rule::from_card(&library.rows()[0].1, false)
        .unwrap()
        .command(
            &initial,
            &Stamp::read(&initial).unwrap(),
            pin,
            &nonce().unwrap(),
        )
        .unwrap();
    forged["edit"]["keyword_gesture"] =
        json!({"revision":initial["gesture"]["revision"],"action":"stop"});
    assert!(run.fixture_command(forged.clone()).is_err());
    forged["edit"]["keyword_reply"] = false.into();
    forged["edit"]["keyword_gesture"]["action"] = "greet".into();
    assert!(run.fixture_command(forged).is_err());
    approve(desk, &initial, &sel, &library);
    accept(desk, 1, message("private-word", "private-author", "小橘"));
    let shown = output::pump(desk, run, |s| s["card"]["start_sample_48k"].is_u64());
    let at = shown["card"]["start_sample_48k"].as_u64().unwrap();
    let done = output::pump(desk, run, |s| {
        s["mix"]["input_mute"]["through_48k"].as_u64().unwrap_or(0) > at + 105600
    });
    assert_eq!(shown["card"]["id"], done["card"]["id"]);
    let last = &done["gesture"]["last"];
    assert_eq!(last["action"], "greet");
    assert_eq!(last["phase"], "completed");
    assert_eq!(last["sample_48k"], at);
    assert!(last["rendered_48k"].is_u64());
    assert_eq!(last["end_48k"], at + 57600);
    assert!(done["card"]["read_aloud"].is_null());
    for i in [1, 2] {
        assert_eq!(connection(&initial, i), connection(&done, i));
        assert_eq!(done["destinations"][i - 1]["quality"]["skipped_frames"], 0);
    }
    accept(desk, 1, Event::Remove("private-word".into()));
    output::pump(desk, run, |s| s["card"]["id"].is_null());
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |i: usize| {
        initial["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let checks = [
        inspect(&files[0], false, 0, at),
        inspect(&dir.join("wide.flv"), false, origin(0), at),
        inspect(&dir.join("tall.flv"), true, origin(1), at),
    ];
    let root = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let id = initial["session_id"].as_str().unwrap();
    let log = orange_sessions::record(&root, 1, id).unwrap();
    assert!(log.answers.is_empty() && log.lost == 0 && log.outputs.len() == 2);
    assert!(
        log.outputs
            .iter()
            .all(|o| o.connections.total == 1 && o.retries == 0)
    );
    let mut data = vec![];
    orange_sessions::export(&root, 1, id, &mut data).unwrap();
    let export = String::from_utf8(data).unwrap();
    for secret in [
        "private-word",
        "private-author",
        "橘子",
        "小爪子",
        "小橘",
        "studio-check",
    ] {
        assert!(!export.contains(secret));
    }
    println!(
        "Keyword duck evidence {}",
        json!({"action":last,"card_start":at,"decoded":checks,"redacted":true,"retries":0,"skips":0,"answers":0,"invalid_commands_rejected":2,"alias_trigger":true})
    );
}

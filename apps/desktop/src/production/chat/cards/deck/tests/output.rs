//! Synthetic dual-output regression. Only the test pattern's blank canvas,
//! local test strings and local FFmpeg listeners participate.
use super::*;
use crate::production::tests::{
    begin, destination, finish, listen, movies, path, prepare, stop, wait,
};
use crate::relay::scenes::Editor;
use orange_program::{
    canvas::Canvas,
    scene::{Deck as SceneDeck, ImageStore},
    video::Rate,
};
use std::{net::TcpListener, path::Path, process::Command, thread};

mod readings;
#[cfg(windows)]
pub(crate) use readings::voice_peaks;

fn inspect(file: &Path, portrait: bool, origin: u64, start: u64) -> Value {
    let (w, h) = if portrait { (180, 320) } else { (320, 180) };
    let raw =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-v", "error", "-xerror", "-i"])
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
    assert!(raw.status.success());
    let frames = raw.stdout.chunks_exact(w * h * 3).collect::<Vec<_>>();
    let mut bright = [0usize; 2];
    let mut blank = 0;
    for step in 0..(15 * 30 + 9) {
        let i = ((start - origin) / 1600) as usize + step;
        let pixels = frames[i].as_chunks::<3>().0;
        let count = |top: bool| {
            let (from, to) = if top {
                (h / 5, h * 46 / 100)
            } else {
                (h * 52 / 100, h * 78 / 100)
            };
            pixels[from * w..to * w]
                .iter()
                .filter(|p| p.iter().all(|&v| v > 110))
                .count()
        };
        let upper = count(true);
        let lower = count(false);
        let slide = step / 120;
        let offset = step % 120;
        if offset >= 90 {
            assert_eq!(upper + lower, 0, "unexpected card at {step}");
            blank += 1;
        } else if (8..82).contains(&offset) {
            if slide % 2 == 0 {
                assert!(lower > 12 && upper == 0, "expected lower at {step}");
            } else {
                assert!(upper > 12 && lower == 0, "expected upper at {step}");
            }
            bright[slide % 2] += 1;
        }
    }
    json!({"portrait":portrait,"frames":frames.len(),"origin_48k":origin,"verified_lower_frames":bright[0],
        "verified_upper_frames":bright[1],"verified_blank_frames":blank})
}

fn control(s: &Value, operation: Edit) -> Value {
    json!({"command":"edit_card_deck","id":s["card"]["id"],"expected":s["card"]["rotation"]["revision"],"operation":operation})
}

#[test]
#[ignore = "packaged media worker and two local FFmpeg listeners"]
fn rotate_two_rounds_and_control_a_second_deck_without_restart() {
    let (dir, _, mut panel) = prepare("card-deck");
    let mut scenes = SceneDeck::default();
    scenes.scenes[0].tone = false;
    scenes.scenes[0].layers.clear();
    scenes.scenes[0].background = [6, 7, 9];
    let editor = Editor::with_assets(scenes, Ok(ImageStore::new(&dir))).independent();
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|p| p.local_addr().unwrap().to_string());
    drop(ports);
    panel.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    panel.profile.rate = Rate::Fps30;
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    let mut deck = sample();
    deck.cards.truncate(2);
    deck.cards[0].text = "synthetic-first".into();
    deck.cards[1].text = "synthetic-next".into();
    for card in &mut deck.cards {
        card.seconds = 3;
    }
    deck.gap_seconds = 1;
    let ctx = egui::Context::default();
    begin(&mut panel, &editor);
    let run = panel.active.as_ref().unwrap();
    let initial = wait(run, |s| {
        Stamp::read(s).is_some()
            && s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1300
            && s["destinations"]
                .as_array()
                .is_some_and(|rows| rows.len() == 2 && rows.iter().all(|r| r["state"] == "sending"))
    });
    let session = initial["session_id"].as_str().unwrap().to_owned();
    let launch = |s: &Value, d: &Deck| {
        let mut review =
            Review::new(&ctx, d, 1, Resolution::P720, Mode::Rotation, Some(s)).unwrap();
        assert!(!review.ready());
        review.page(&ctx, 1).unwrap();
        let id = nonce().unwrap();
        let cmd = review.command(d, s, &id).unwrap();
        assert!(run.try_command(cmd));
        wait(run, |s| {
            s["card"]["id"] == id && s["card"]["start_sample_48k"].is_u64()
        })
    };
    let first = launch(&initial, &deck);
    let start = first["card"]["start_sample_48k"].as_u64().unwrap();
    assert_eq!(first["card"]["rotation"]["rounds"], 2);
    let stale = control(&first, Edit::Next);
    deck.cards.reverse();
    deck.rounds = 0;
    let gap = wait(run, |s| s["card"]["rotation"]["gap"] == true);
    assert_ne!(
        gap["card"]["rotation"]["revision"],
        first["card"]["rotation"]["revision"]
    );
    run.send(stale);
    let last = wait(run, |s| {
        s["card"]["rotation"]["round"] == 2
            && s["card"]["rotation"]["index"] == 2
            && s["card"]["rotation"]["gap"] == false
    });
    assert_eq!(last["card"]["rotation"]["revision"], 7);
    assert_eq!(last["card"]["revision"], first["card"]["revision"]);
    let done = wait(run, |s| s["card"]["last"] == "complete");
    assert!(done["card"]["id"].is_null() && done["recording"]["state"] == "recording");
    thread::sleep(Duration::from_millis(500));
    let second = launch(&run.state().snapshot, &deck);
    thread::sleep(Duration::from_millis(480));
    run.send(control(&second, Edit::Pause));
    let paused = wait(run, |s| s["card"]["rotation"]["paused"] == true);
    let remaining = paused["card"]["remaining_ms"].as_u64().unwrap();
    thread::sleep(Duration::from_millis(750));
    let frozen = run.state().snapshot;
    assert_eq!(frozen["card"]["remaining_ms"], remaining);
    assert!(
        frozen["recording"]["duration_ms"].as_u64().unwrap()
            > paused["recording"]["duration_ms"].as_u64().unwrap()
    );
    run.send(control(&paused, Edit::Resume));
    let playing = wait(run, |s| s["card"]["rotation"]["paused"] == false);
    run.send(control(&playing, Edit::Next));
    let skipped = wait(run, |s| s["card"]["rotation"]["index"] == 2);
    assert_eq!(skipped["card"]["rotation"]["round"], 1);
    assert_eq!(skipped["card"]["rotation"]["gap"], false);
    run.send(
        json!({"command":"set_standby","expected":skipped["standby"]["revision"],"active":true}),
    );
    let covered = wait(run, |s| {
        s["card"]["last"] == "covered" && s["standby"]["pending"] == false
    });
    assert!(covered["card"]["id"].is_null());
    for i in 0..2 {
        assert_eq!(
            initial["destinations"][i]["connection"],
            covered["destinations"][i]["connection"]
        );
    }
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let root = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let log = orange_sessions::record(&root, 1, &session).unwrap();
    assert_eq!(log.lost, 0);
    assert!(
        log.outputs
            .iter()
            .all(|r| r.connections.total == 1 && r.retries == 0)
    );
    let events = log
        .events
        .iter()
        .filter(|e| e.2 == "live_card")
        .map(|e| e.3.clone())
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 13);
    assert!(events.iter().any(
        |e| e.contains("信息卡轮播结束") && e.ends_with(&format!("{} ms", start / 48 + 15_000))
    ));
    let mut bytes = Vec::new();
    orange_sessions::export(&root, 1, &session, &mut bytes).unwrap();
    let diag = String::from_utf8(bytes).unwrap();
    for private in [
        "synthetic-first",
        "synthetic-next",
        "studio-check",
        "127.0.0.1",
        first["card"]["id"].as_str().unwrap(),
    ] {
        assert!(!diag.contains(private));
    }
    let films = movies(&dir);
    assert_eq!(films.len(), 1);
    let origin = |i: usize| {
        initial["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let result = json!({"version":env!("CARGO_PKG_VERSION"),"fps":30,"os":std::env::consts::OS,"cards":2,"rounds":2,"delay_seconds":1,
        "scheduled_samples":720000,"start_sample":start,"events":events,"paused_remaining_ms":remaining,
        "recording_advanced_while_paused":true,"stale_next_refused":true,"early_next":true,"cover_cancelled":true,
        "frozen_on_air":true,"text_redacted":true,"retries":0,
        "recording":inspect(&films[0],false,0,start),"wide":inspect(&dir.join("wide.flv"),false,origin(0),start),
        "tall":inspect(&dir.join("tall.flv"),true,origin(1),start)});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
    println!("Card rotation {result}");
}

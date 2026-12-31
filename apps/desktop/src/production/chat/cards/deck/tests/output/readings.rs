//! Exercise local synthesis, the programme clock and all three audio encodes.
use super::*;
use orange_program::scene::ticker::Direction;

pub(crate) fn voice_peaks(file: &Path, origin: u64, windows: &[(u64, u64, bool)]) -> Vec<u16> {
    let raw =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-v", "error", "-xerror", "-i"])
            .arg(file)
            .args(["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"])
            .output()
            .unwrap();
    assert!(raw.status.success());
    let samples = raw.stdout.as_chunks::<2>().0;
    let peak = |slice: &[[u8; 2]]| {
        slice
            .iter()
            .map(|v| i16::from_le_bytes(*v).unsigned_abs())
            .max()
            .unwrap()
    };
    windows
        .iter()
        .map(|&(start, end, spoken)| {
            let n = peak(&samples[(start - origin) as usize..(end - origin) as usize]);
            assert!(
                if spoken { n > 650 } else { n <= 2 },
                "{file:?} {start}..{end} expected speech {spoken}, peak {n}"
            );
            n
        })
        .collect()
}

#[test]
#[ignore = "Mandarin system voice, packaged worker and local FFmpeg listeners"]
fn spoken_rotation_pauses_resumes_and_skips_to_a_silent_card() {
    let (dir, _, mut panel) = prepare("spoken-deck");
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
    panel.profile.rate = Rate::Fps25;
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    let mut deck = sample();
    deck.cards.truncate(2);
    let line = "欢迎来到宠物街，今天我们先去看看小猫，再和小狗一起去公园散步。";
    deck.cards[0].text = line.into();
    deck.cards[0].scroll = Some(Direction::Left);
    deck.cards[0].seconds = 24;
    deck.cards[1].seconds = 3;
    deck.rounds = 1;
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
    let through = |s: &Value| {
        s["mix"]["input_mute"]["through_48k"]
            .as_u64()
            .unwrap_or_default()
    };
    assert_eq!(initial["card"]["narrator"], "system");
    let mut review = Review::new(
        &ctx,
        &deck,
        0,
        Resolution::P720,
        Mode::Rotation,
        Some(&initial),
    )
    .unwrap();
    review.spoken[0] = true;
    review.page(&ctx, 1).unwrap();
    let cmd = review.command(&deck, &initial, &nonce().unwrap()).unwrap();
    assert_eq!(cmd["edit"]["read_aloud"], json!([1]));
    run.fixture_command(cmd).unwrap();
    let first = wait(run, |s| {
        s["card"]["read_aloud"] == true && s["card"]["start_sample_48k"].is_u64()
    });
    assert_eq!(first["card"]["ticker"], "left");
    assert!(!first.to_string().contains(line));
    let start = first["card"]["start_sample_48k"].as_u64().unwrap();
    wait(run, |s| through(s) > start + 48000);
    run.send(control(&first, Edit::Pause));
    let paused = wait(run, |s| s["card"]["rotation"]["paused"] == true);
    let hold = through(&paused);
    let frozen = wait(run, |s| through(s) > hold + 72000);
    assert_eq!(
        frozen["card"]["remaining_ms"],
        paused["card"]["remaining_ms"]
    );
    run.send(control(&paused, Edit::Resume));
    let resumed = wait(run, |s| s["card"]["rotation"]["paused"] == false);
    let restart = through(&resumed);
    wait(run, |s| through(s) > restart + 72000);
    run.send(control(&resumed, Edit::Next));
    let next = wait(run, |s| s["card"]["rotation"]["index"] == 2);
    assert!(next["card"]["read_aloud"].is_null());
    let silent = through(&next);
    let off = wait(run, |s| s["card"]["last"] == "complete");
    let end = through(&off);
    wait(run, |s| through(s) > end + 48000);
    // Reject a new clip which would overrun the approved card duration.
    let mut too_short = deck.clone();
    too_short.cards[0].seconds = 3;
    let s = run.state().snapshot;
    let mut one = Review::new(
        &ctx,
        &too_short,
        0,
        Resolution::P720,
        Mode::Single,
        Some(&s),
    )
    .unwrap();
    one.spoken[0] = true;
    assert!(
        run.fixture_command(one.command(&too_short, &s, &nonce().unwrap()).unwrap())
            .is_err()
    );
    let done = run.state().snapshot;
    assert_eq!(done["card"]["revision"], s["card"]["revision"]);
    for i in 0..2 {
        assert_eq!(
            done["destinations"][i]["connection"],
            initial["destinations"][i]["connection"]
        );
        assert_eq!(done["destinations"][i]["quality"]["retries"], 0);
    }
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let windows = [
        (start - 38400, start - 9600, false),
        (start + 4800, hold - 9600, true),
        (hold + 14400, hold + 57600, false),
        (restart + 4800, restart + 62400, true),
        (silent + 14400, end - 4800, false),
        (end + 9600, end + 33600, false),
    ];
    let films = movies(&dir);
    assert_eq!(films.len(), 1);
    let origin = |i: usize| {
        initial["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let peaks = [
        voice_peaks(&films[0], 0, &windows),
        voice_peaks(&dir.join("wide.flv"), origin(0), &windows),
        voice_peaks(&dir.join("tall.flv"), origin(1), &windows),
    ];
    let root = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let log = orange_sessions::record(&root, 1, &session).unwrap();
    assert!(log.answers.is_empty() && log.lost == 0);
    let events = log
        .events
        .iter()
        .filter(|e| e.2 == "live_card" && e.3.contains("已授权朗读"))
        .count();
    assert_eq!(events, 3);
    let mut bytes = Vec::new();
    orange_sessions::export(&root, 1, &session, &mut bytes).unwrap();
    let report = String::from_utf8(bytes).unwrap();
    for forbidden in [line, "studio-check", "127.0.0.1"] {
        assert!(!report.contains(forbidden));
    }
    println!(
        "Spoken deck evidence {}",
        json!({"peaks":peaks,"windows_48k":windows,"read_events":events,"no_reconnect":true,"overrun_rejected":true,"redacted":true})
    );
}

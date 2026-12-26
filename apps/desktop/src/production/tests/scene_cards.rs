//! Exercise the shipped room via the normal operator and authenticated worker.
//! The listeners and archive live in a disposable profile.
use super::*;
use std::path::Path;

fn pixels(file: &Path, portrait: bool, origin: u64, applied: &[u64]) -> Value {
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
    let stride = w * h * 3;
    let frames = raw.stdout.chunks_exact(stride).collect::<Vec<_>>();
    let mut checks = vec![];
    for (index, sample) in applied.iter().enumerate() {
        let i = ((*sample - origin) / 1920) as usize;
        let top = index % 2 == 1;
        let y = if top {
            h * 23 / 100 + 4
        } else {
            h * 74 / 100 - 5
        };
        let dark = |f: usize| {
            let pixels = frames[f].as_chunks::<3>().0;
            (y..y + 3)
                .flat_map(|row| (w * 15 / 100..w * 70 / 100).map(move |x| pixels[row * w + x]))
                .filter(|[r, g, b]| *r < 47 && *g < 55 && *b < 68)
                .count()
        };
        let duration = if index == 0 || index == 3 { 8 } else { 10 };
        let before = dark(i + 15);
        let visible = dark(i + 50);
        let after = dark(i + 25 * (duration + 1) + 5);
        assert!(
            visible > before + 90 && visible > after + 90,
            "cue {index}, portrait {portrait}: {before} / {visible} / {after}"
        );
        checks.push([before, visible, after]);
    }
    json!({"frames":frames.len(),"origin_48k":origin,"portrait":portrait,"before_during_after":checks})
}

#[test]
#[ignore = "shipped example, two local FFmpeg listeners and the packaged studio worker"]
fn shipped_pet_street_room_times_four_cards_after_confirmed_takes() {
    let (dir, _, mut p) = prepare("scene-cards");
    let home = background::root();
    let (room, deck) = crate::scene_studio::transfer::tests::install_pet_street(&home);
    assert_eq!(room, 2);
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(&home))).independent();
    p.bind_room(room, &home.join("rooms/2"));
    assert!(!p.busy() && !p.unsaved_cards() && !p.unsaved_playlist());
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let until = Instant::now() + Duration::from_secs(10);
    while editor.ready().is_none() {
        assert!(Instant::now() < until);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| editor.edit(ui, |_| Ok(())));
        });
        thread::sleep(Duration::from_millis(25));
    }
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|p| p.local_addr().unwrap().to_string());
    drop(ports);
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    p.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    p.open = true;
    begin(&mut p, &editor);
    let initial = wait(p.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1300
            && s["destinations"]
                .as_array()
                .is_some_and(|v| v.iter().all(|d| d["state"] == "sending"))
    });
    let session = initial["session_id"].as_str().unwrap().to_owned();
    for name in [
        "场景轮播",
        "核对轮播…",
        "确认开始轮播",
        "已核对全部随场卡片，同意在所有输出中显示",
        "确认开始轮播",
    ] {
        assert!(p.active.as_ref().unwrap().state().snapshot["scene"]["playlist"].is_null());
        preload::click_in(&ctx, &mut p, &mut editor, name, &["studio-check"]);
    }
    let run = p.active.as_ref().unwrap();
    let mut applied = vec![];
    let mut starts = vec![];
    let mut stale = None;
    for i in 1..=4 {
        let state = wait(run, |s| {
            s["scene"]["version"] == i && s["scene"]["playlist"]["card"]["visible"] == true
        });
        let card = &state["scene"]["playlist"]["card"];
        assert_eq!(card["index"], i);
        let at = state["scene"]["sample_48k"].as_u64().unwrap();
        let due = card["due_sample_48k"].as_u64().unwrap();
        assert_eq!(due, at + 48000);
        assert!(!state.to_string().contains("猫咪晒太阳"));
        if i == 1 {
            stale = Some(
                json!({"command":"hide_scene_card","run":card["run"],"version":card["version"]}),
            );
        } else if i == 2 {
            assert!(run.fixture_command(stale.take().unwrap()).is_err());
        }
        applied.push(at);
        starts.push(due);
    }
    let done = wait(run, |s| {
        s["scene"]["playlist"]["event"]["phase"] == "complete"
            && s["scene"]["playlist"]["card"].is_null()
    });
    assert_eq!(done["recording"]["state"], "recording");
    for i in 0..2 {
        assert_eq!(
            initial["destinations"][i]["connection"],
            done["destinations"][i]["connection"]
        );
    }
    thread::sleep(Duration::from_millis(650));
    stop(&mut p);
    finish(&mut wide);
    finish(&mut tall);
    let log = orange_sessions::record(&home, room, &session).unwrap();
    assert_eq!(log.lost, 0);
    assert!(
        log.outputs
            .iter()
            .all(|o| o.retries == 0 && o.connections.total == 1)
    );
    let mut diag = vec![];
    orange_sessions::export(&home, room, &session, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    for private in [
        "猫咪晒太阳",
        "欢迎来到宠物街",
        "下次见",
        "给小家伙起个名字",
        "studio-check",
        "127.0.0.1",
        "card_sha256",
    ] {
        assert!(!diag.contains(private));
    }
    let notes = log
        .events
        .iter()
        .filter(|e| e.2 == "scene_card")
        .map(|e| e.3.clone())
        .collect::<Vec<_>>();
    assert_eq!(notes.len(), 12);
    let clips = movies(&dir);
    assert_eq!(clips.len(), 1);
    let origin = |index: usize| {
        initial["destinations"][index]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"fps":25,"room":room,"applied_48k":applied,
        "due_48k":starts,"events":notes,"stale_dismiss_rejected":true,"confirmation_required":true,
        "retries":0,"lost":0,"text_redacted":true,"recording_continued":true,
        "local":pixels(&clips[0],false,0,&applied),"wide":pixels(&dir.join("wide.flv"),false,origin(0),&applied),
        "tall":pixels(&dir.join("tall.flv"),true,origin(1),&applied)});
    fs::write(
        dir.join("verified.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("Scene cards {report}");
}

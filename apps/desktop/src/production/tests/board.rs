//! Preview a saved layout through the actual editor during a dual-output
//! recording. Verify the first frame of the cut independently in each file.
use super::*;
use orange_program::scene::Scene;

fn verify(file: &std::path::Path, origin_ms: u64, cut: u64) -> Value {
    let video =
        Command::new(path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
            .args(["-nostdin", "-xerror", "-v", "error", "-i"])
            .arg(file)
            .args([
                "-an",
                "-vf",
                "scale=1:1:flags=area",
                "-fps_mode",
                "passthrough",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "-",
            ])
            .output()
            .unwrap();
    assert!(video.status.success());
    let frames = video.stdout.as_chunks::<3>().0;
    let mut counts = [0, 0];
    for (i, [r, g, b]) in frames.iter().copied().enumerate() {
        let at = origin_ms * 48 + i as u64 * 1920;
        assert!(g < 70);
        if at < cut {
            assert!(r > 165 && b < 75, "unexpected preview leak at {at}");
            counts[0] += 1;
        } else {
            assert!(b > 165 && r < 75, "cut missing at {at}");
            counts[1] += 1;
        }
    }
    assert!(counts[0] >= 24 && counts[1] >= 20);
    json!({"origin_ms":origin_ms,"before":counts[0],"after":counts[1]})
}

#[test]
#[ignore = "isolated studio, packaged worker, FFmpeg and two local receivers"]
fn live_scene_overview_changes_only_the_preview_until_an_explicit_take() {
    let (dir, _, mut panel) = prepare("board-live");
    let mut deck = Deck::default();
    deck.scenes = [(1, "Red", [218, 21, 30]), (2, "Blue", [24, 41, 213])]
        .into_iter()
        .map(|(id, name, bg)| {
            let mut scene = Scene::new(id, name.into());
            scene.background = bg;
            scene
        })
        .collect();
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
    panel.open = true;
    panel.profile.rate = Rate::Fps25;
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|p| p.local_addr().unwrap().to_string());
    drop(ports);
    panel.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut panel, &editor);
    let initial = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"]
            .as_u64()
            .is_some_and(|v| v > 1450)
            && s["destinations"]
                .as_array()
                .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|d| d["state"] == "sending"))
    });
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    for label in ["场景速览…", "选为预览 #2"] {
        crate::relay::scenes::choose_in_editor(&mut editor, &ctx, label);
    }
    assert_eq!(editor.ready().unwrap().id, 2);
    crate::relay::scenes::choose_in_editor(&mut editor, &ctx, "场景速览…");
    assert!(editor.browsing(&ctx));
    press(&mut panel, &mut editor, egui::Key::F9, true);
    thread::sleep(Duration::from_millis(650));
    let held = panel.active.as_ref().unwrap().state().snapshot;
    assert_eq!(held["scene"]["id"], 1);
    assert_eq!(held["scene"]["pending"], false);
    assert!(
        held["recording"]["duration_ms"].as_u64().unwrap()
            > initial["recording"]["duration_ms"].as_u64().unwrap() + 300
    );
    crate::relay::scenes::choose_in_editor(&mut editor, &ctx, "关闭速览");
    assert!(!editor.pending());
    press(&mut panel, &mut editor, egui::Key::F9, true);
    let changed = wait(panel.active.as_ref().unwrap(), |s| {
        s["scene"]["id"] == 2 && s["scene"]["pending"] == false
    });
    let cut = changed["scene"]["sample_48k"].as_u64().unwrap();
    assert!(cut.is_multiple_of(1920));
    let end = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > cut / 48 + 1200
    });
    assert_eq!(end["scene"]["version"], 1);
    assert_eq!(initial["recording"]["run"], end["recording"]["run"]);
    for i in 0..2 {
        assert_eq!(
            initial["destinations"][i]["connection"],
            end["destinations"][i]["connection"]
        );
    }
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |i: usize| {
        initial["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
    };
    eprintln!(
        "Scene overview evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"pointer":true,"f9_held":true,
        "connections_kept":true,"same_recording":true,"cut_48k":cut,
        "wide":verify(&dir.join("wide.flv"),origin(0),cut),
        "tall":verify(&dir.join("tall.flv"),origin(1),cut),
        "recording":verify(&files[0],0,cut)})
    );
}

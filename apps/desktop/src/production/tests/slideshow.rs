use super::*;
use orange_program::scene::slideshow::{Show, Slide};

#[test]
#[ignore = "isolated scene studio, native worker, slideshow review and background handoff"]
fn slideshow_end_panel_rechecks_link_and_retains_paused_take() {
    use orange_program::scene::slideshow::End;
    let (dir, _, mut panel) = prepare("slide-schedule");
    let _cleanup = background::Cleanup;
    let blank = colour(&dir, 1, [0; 3]);
    let mut next = colour(&dir, 2, [35, 105, 67]);
    let mut origin = Scene::new(3, "Manual".into());
    let store = ImageStore::new(&background::root());
    let mut show = Show {
        end: End::Hold,
        start_paused: true,
        ..Default::default()
    };
    for rgba in [[245, 13, 8, 255], [45, 179, 97, 255]] {
        let path = dir.join(format!("schedule-{}.png", show.slides.len()));
        image::RgbaImage::from_pixel(64, 36, image::Rgba(rgba))
            .save(&path)
            .unwrap();
        show.slides.push(Slide {
            digest: store.import_file(&path).unwrap(),
            duration_ms: 900,
        });
    }
    let digest = show.slides[0].digest.clone();
    origin.add(Input::Slideshow { show }).unwrap();
    panel.open = true;
    begin(&mut panel, &blank);
    wait(run(&panel), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 390
    });
    run(&panel)
        .fixture_command(json!({"command":"take_scene","expected":0,"scene":origin}))
        .unwrap();
    let initial = wait(run(&panel), |s| s["scene"]["version"] == 1);
    let session = initial["session_id"].as_str().unwrap();
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click = |p: &mut Panel, e: &mut Editor, label: &str| {
        preload::click_in(&ctx, p, e, label, &[&digest, "schedule-0.png"])
    };
    click(&mut panel, &mut next, "预载预览素材");
    preload::ready(run(&panel));
    click(&mut panel, &mut next, "图片轮播 #1 播完");
    click(&mut panel, &mut next, "安排切场…");
    click(&mut panel, &mut next, "确认自动切场");
    let armed = wait(run(&panel), |s| {
        s["scene"]["automatic"]["slideshow_paused"] == true
    });
    assert_eq!(armed["scene"]["automatic"]["remaining_ms"], 1800);
    click(&mut panel, &mut next, "下一张");
    click(&mut panel, &mut next, "取消图片操作");
    assert_eq!(
        run(&panel).state().snapshot["scene"]["slideshows"]["revision"],
        0
    );
    click(&mut panel, &mut next, "下一张");
    click(&mut panel, &mut next, "确认联动操作");
    wait(run(&panel), |s| {
        s["scene"]["automatic"]["remaining_ms"] == 900
    });
    background::detach(&mut panel);
    drop(panel);
    let mut panel = background::reopen(&mut next);
    panel.open = true;
    let held = wait(run(&panel), |s| {
        s["scene"]["automatic"]["slideshow_paused"] == true
    });
    assert_eq!(held["session_id"], session);
    assert_eq!(held["scene"]["automatic"]["remaining_ms"], 900);
    click(&mut panel, &mut next, "继续轮播图片");
    click(&mut panel, &mut next, "确认联动操作");
    let done = wait(run(&panel), |s| s["scene"]["version"] == 2);
    assert_eq!(done["scene"]["id"], 2);
    stop(&mut panel);
    let mut data = vec![];
    orange_sessions::export(&background::root(), 1, session, &mut data).unwrap();
    let raw = std::str::from_utf8(&data).unwrap();
    assert!(!raw.contains(&digest) && !raw.contains("schedule-0.png"));
    let events: Vec<_> = raw
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter_map(|item| item.get("slideshow").cloned())
        .collect();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["action"]["kind"], "jump");
    assert_eq!(events[1]["action"]["kind"], "resume");
    assert!(
        events
            .iter()
            .all(|e| e["link"]["kind"] == "automatic" && e["applied"] == true)
    );
    let resumed = events[1]["sample_48k"].as_u64().unwrap();
    let cut = done["scene"]["automatic"]["event"]["triggered_48k"]
        .as_u64()
        .unwrap();
    assert_eq!(cut, resumed + 23 * 1920);
    println!(
        "Slide schedule desk evidence {}",
        json!({"paused_remaining_ms":900,"reopened":true,
        "cancelled_review_excluded":true,"actions":events,"triggered_48k":cut,"redacted":true})
    );
}

#[test]
#[ignore = "disposable profile, packaged native worker, MP4 and background handoff"]
fn slideshow_panel_can_step_a_paused_show_and_reattach() {
    let (dir, _, mut panel) = prepare("slideshow");
    let _cleanup = background::Cleanup;
    let blank = colour(&dir, 1, [0; 3]);
    let mut next = colour(&dir, 2, [76, 22, 10]);
    let mut scene = Scene::new(3, "Gallery".into());
    let store = ImageStore::new(&background::root());
    let mut show = Show {
        start_paused: true,
        ..Default::default()
    };
    for colour in [[255u8, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]] {
        let path = dir.join(format!("private-slide-{}.png", show.slides.len()));
        image::RgbaImage::from_pixel(36, 19, image::Rgba(colour))
            .save(&path)
            .unwrap();
        show.slides.push(Slide {
            digest: store.import_file(&path).unwrap(),
            duration_ms: 3000,
        });
    }
    let digest = show.slides[0].digest.clone();
    scene.add(Input::Slideshow { show }).unwrap();
    panel.open = true;
    begin(&mut panel, &blank);
    wait(run(&panel), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 300
    });
    run(&panel)
        .fixture_command(json!({"command":"take_scene","expected":0,"scene":scene}))
        .unwrap();
    let first = wait(run(&panel), |s| s["scene"]["version"] == 1);
    let id = first["session_id"].as_str().unwrap();
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click = |p: &mut Panel, e: &mut Editor, label: &str| {
        preload::click_in(&ctx, p, e, label, &[&digest, "private-slide-"])
    };
    let check = |p: &Panel, revision: u64, page: u8, paused: bool| {
        let s = wait(run(p), |s| {
            s["scene"]["slideshows"]["revision"] == revision
                && s["scene"]["slideshows"]["pending"] == false
        });
        assert_eq!(s["session_id"], id);
        assert!(!s.to_string().contains(&digest));
        let row = &s["scene"]["slideshows"]["items"][0];
        assert_eq!(row["page"], page);
        assert_eq!(row["paused"], paused);
        if paused && revision < 3 {
            assert_eq!(row["remaining_ms"], 3000);
        }
    };
    check(&panel, 0, 1, true);
    click(&mut panel, &mut next, "下一张");
    check(&panel, 1, 2, true);
    background::detach(&mut panel);
    drop(panel);
    let mut panel = background::reopen(&mut next);
    panel.open = true;
    check(&panel, 1, 2, true);
    click(&mut panel, &mut next, "上一张");
    check(&panel, 2, 1, true);
    click(&mut panel, &mut next, "继续轮播图片");
    check(&panel, 3, 1, false);
    click(&mut panel, &mut next, "暂停轮播图片");
    check(&panel, 4, 1, true);
    click(&mut panel, &mut next, "重播图片");
    check(&panel, 5, 1, false);
    stop(&mut panel);
    let mut bytes = vec![];
    orange_sessions::export(&background::root(), 1, id, &mut bytes).unwrap();
    let log = std::str::from_utf8(&bytes).unwrap();
    assert!(!log.contains(&digest) && !log.contains("private-slide-"));
    let entries: Vec<_> = log
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .filter_map(|v| v.get("slideshow").cloned())
        .collect();
    assert_eq!(entries.len(), 5);
    assert!(entries.iter().all(|e| e["applied"] == true));
    println!(
        "Slide desk evidence {}",
        json!({"manual_first":true,"reattached":true,"redacted":true,"events":entries})
    );
}

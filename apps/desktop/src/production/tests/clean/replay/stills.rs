use super::*;
use orange_program::monitor_feed::Still;
use orange_program::scene::{
    Rect,
    capture::curtain::{Edit, regions::Change},
};
use orange_program::video::Resolution;

#[test]
#[ignore = "isolated studio, packaged worker and a local MP4"]
fn live_stills_invalidate_old_pictures_on_mask_changes_and_standby() {
    for (canvas, resolution, label) in [
        (Canvas::Landscape, Resolution::P540, "截取横屏原帧"),
        (Canvas::Portrait, Resolution::P1080, "截取竖屏原帧"),
    ] {
        let (dir, _, mut panel) = prepare(&format!("still-mask-{}", canvas.key()));
        let mut deck = Deck::default();
        deck.scenes[0] = Scene::new(1, "Still privacy".into());
        deck.scenes[0].background = [30, 80, 175];
        let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(&dir))).independent();
        panel.open = true;
        panel.profile.resolution = resolution;
        panel.recording.as_mut().unwrap().canvas = Some(canvas);
        begin(&mut panel, &editor);
        let first = wait(panel.active.as_ref().unwrap(), |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 500
        });
        let session = first["session_id"].as_str().unwrap();
        let key = |s: &Value| Still {
            canvas,
            standby: s["standby"]["revision"].as_u64().unwrap(),
            cover: s["scene"]["capture_cover"]["revision"].as_u64(),
        };
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        preload::click_in(&ctx, &mut panel, &mut editor, label, &[]);
        let (before, original) = panel.viewer.still.save_test(&ctx, &dir.join("before.png"));
        assert_eq!(original.dimensions(), resolution.size(canvas));
        assert!(original.pixels().all(|p| p.0 == [30, 80, 175, 255]));
        drop(original);
        // Leave the first review open. The next privacy revision must
        // close it and offer a fresh capture without an intervening click.
        let run = panel.active.as_ref().unwrap();
        let state = run.state().snapshot;
        let request = key(&state);
        let endpoint = run.listener(session).unwrap();
        let edit = Edit::OutputMask {
            change: Change::Add {
                canvas,
                both: false,
                rect: Rect {
                    w: 250,
                    ..Rect::FULL
                },
            },
            version: state["scene"]["version"].as_u64().unwrap(),
            gate: Some(request.standby),
            revision: request.cover.unwrap(),
            seen_ms: state["scene"]["capture_cover"]["now_ms"].as_u64().unwrap(),
        };
        run.send(json!({"command":"capture_cover","edit":edit}));
        let covered = wait(run, |s| {
            key(s).cover > request.cover && s["scene"]["capture_cover"]["pending"] == false
        });
        let applied = covered["scene"]["capture_cover"]["sample_48k"]
            .as_u64()
            .unwrap();
        monitor::still::Panel::denied_for_test(endpoint.clone(), session, request);
        preload::click_in(&ctx, &mut panel, &mut editor, label, &[]);
        let (at, masked) = panel.viewer.still.save_test(&ctx, &dir.join("masked.png"));
        assert!(before < applied && applied <= at);
        assert_eq!(masked.dimensions(), resolution.size(canvas));
        let edge = masked.width() / 4;
        assert!(masked.enumerate_pixels().all(|(x, _, p)| p.0
            == if x < edge {
                [0, 0, 0, 255]
            } else {
                [30, 80, 175, 255]
            }));
        press(&mut panel, &mut editor, egui::Key::F6, true);
        let standby = wait(panel.active.as_ref().unwrap(), |s| {
            s["standby"]["active"] == true && s["standby"]["pending"] == false
        });
        monitor::still::Panel::denied_for_test(endpoint.clone(), session, key(&covered));
        monitor::still::Panel::denied_for_test(endpoint, session, key(&standby));
        stop(&mut panel);
        let history = orange_sessions::record(&background::root(), 1, session).unwrap();
        assert_eq!(history.recordings.len(), 1);
        assert!(history.recordings[0].complete);
        println!(
            "Masked still evidence {}",
            json!({"canvas":canvas,"size":masked.dimensions(),"masked_columns":edge,
            "first_48k":before,"mask_48k":applied,"second_48k":at,"prior_review_retired":true,
            "old_revision_denied":true,"standby_denied":true,"recording_sealed":true})
        );
    }
}

#[test]
#[ignore = "packaged worker, disposable studio, FFmpeg and dual local receivers"]
fn live_stills_keep_the_public_overlay_during_clean_recording() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let (dir, _, mut panel) = prepare(&format!("stills-{}", rate.fps()));
        let mut editor = input(&dir);
        let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
        let addrs = ports
            .each_ref()
            .map(|p| p.local_addr().unwrap().to_string());
        drop(ports);
        let mut wide = listen(&dir, &addrs[0], "wide");
        let mut tall = listen(&dir, &addrs[1], "tall");
        panel.profile.rate = rate;
        let resolution = panel.profile.resolution;
        panel.destinations = vec![
            destination(&addrs[0], Canvas::Landscape),
            destination(&addrs[1], Canvas::Portrait),
        ];
        panel.recording.as_mut().unwrap().clean = true;
        panel.open = true;
        begin(&mut panel, &editor);
        let initial = wait(panel.active.as_ref().unwrap(), |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or_default() > 1250
                && s["destinations"]
                    .as_array()
                    .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|d| d["state"] == "sending"))
        });
        let session = initial["session_id"].as_str().unwrap();
        assert_eq!(initial["recording"]["clean"], true);
        assert_eq!(initial["still_canvases"], json!(["landscape", "portrait"]));
        let request = Still {
            canvas: Canvas::Landscape,
            standby: initial["standby"]["revision"].as_u64().unwrap(),
            cover: initial["scene"]["capture_cover"]["revision"].as_u64(),
        };
        let endpoint = panel.active.as_ref().unwrap().listener(session).unwrap();
        let deny = monitor::still::Panel::denied_for_test;
        deny(endpoint.clone(), "expired-session", request);
        deny(
            endpoint.clone(),
            session,
            Still {
                standby: request.standby + 1,
                ..request
            },
        );
        deny(
            endpoint,
            session,
            Still {
                cover: None,
                ..request
            },
        );
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut pictures = vec![];
        let mut last = 0;
        for (label, canvas) in [
            ("截取横屏原帧", Canvas::Landscape),
            ("截取竖屏原帧", Canvas::Portrait),
        ] {
            let file = dir.join(format!("{}.png", canvas.key()));
            preload::click_in(&ctx, &mut panel, &mut editor, label, &["studio-check"]);
            assert!(!file.exists());
            let (at, img) = panel.viewer.still.save_test(&ctx, &file);
            assert!(at > last && at.is_multiple_of(rate.samples() as u64));
            last = at;
            assert_eq!(img.dimensions(), resolution.size(canvas));
            assert!(
                img.pixels().all(|p| p.0 == [222, 26, 12, 255]),
                "unexpected pixel {:?}",
                img.get_pixel(1, 1)
            );
            pictures.push(json!({"canvas":canvas,"sample_48k":at,"size":img.dimensions(),"rgba":img.get_pixel(1,1).0}));
            preload::click_in(&ctx, &mut panel, &mut editor, "关闭节目截图", &[]);
        }
        let end = wait(panel.active.as_ref().unwrap(), |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or_default() > last / 48 + 400
        });
        for i in 0..2 {
            assert_eq!(
                end["destinations"][i]["connection"],
                initial["destinations"][i]["connection"]
            );
        }
        assert_eq!(end["recording"]["run"], initial["recording"]["run"]);
        assert_eq!(end["scene"]["version"], initial["scene"]["version"]);
        stop(&mut panel);
        finish(&mut wide);
        finish(&mut tall);
        let history = orange_sessions::record(&background::root(), 1, session).unwrap();
        assert_eq!(history.recordings.len(), 1);
        assert!(history.recordings[0].complete);
        let public = ["wide.flv", "tall.flv"].map(|name| inspect(&dir.join(name), false));
        let private = inspect(Path::new(&history.recordings[0].path), true);
        let mut audit = vec![];
        orange_sessions::export(&background::root(), 1, session, &mut audit).unwrap();
        let text = String::from_utf8(audit).unwrap();
        for name in ["landscape.png", "portrait.png", "studio-check"] {
            assert!(!text.contains(name));
        }
        println!(
            "Live still evidence {}",
            json!({"fps":rate.fps(),"pictures":pictures,
            "public":public,"clean":private,"same_connections":true,"same_recording":true,
            "stale_denied":true,"no_overwrite":true,"private_names_absent":true})
        );
    }
}

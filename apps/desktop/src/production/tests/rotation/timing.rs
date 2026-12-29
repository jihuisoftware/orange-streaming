//! Hold the old programme until a fixed time, then run two complete rounds.
use super::*;
use crate::production::playlist::preset::Preset;
fn inspect(file: &Path, rate: Rate, tall: bool, origin: u64, cuts: [u64; 4]) -> Value {
    let placement::Frames {
        size: [w, h],
        counts,
        gaps,
        rgb,
    } = placement::decode(file, rate, tall);
    let step = rate.samples() as u64;
    let mut spans = [0; 5];
    for (i, frame) in rgb.chunks_exact(w * h * 3).enumerate() {
        let sample = ((origin + step / 2) / step + i as u64) * step;
        let visit = cuts.partition_point(|&cut| cut <= sample);
        let at = 3 * (w * h / 2 + w / 2);
        let c = &frame[at..at + 3];
        let good = if visit.is_multiple_of(2) {
            c[0] > 145 && c[1] < 75
        } else {
            c[1] > 145 && c[0] < 75
        };
        assert!(good, "sample {sample}, visit {visit}, pixel {c:?}");
        spans[visit] += 1;
    }
    assert!(spans[0] > 40 && spans[4] > 15);
    assert_eq!(spans[1..4], [rate.fps(); 3]);
    json!({"tall":tall,"origin_48k":origin,"frames":counts[0],"spans":spans,"aac_packets":counts[1],"max_pts_error_us":gaps})
}
#[test]
#[ignore = "packaged studio, isolated profiles, recording and two local RTMP receivers"]
fn scheduled_playlist_runs_two_rounds_after_studio_detaches() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let (dir, _, mut panel) = prepare(&format!("clock-list-{}", rate.fps()));
        let _cleanup = background::Cleanup;
        let storage = dir.join("settings");
        fs::create_dir(&storage).unwrap();
        panel.bind_room(1, &storage);
        let mut deck = Deck::default();
        deck.scenes[0] = slide(1, [210, 21, 16]);
        deck.scenes[1] = slide(2, [12, 211, 34]);
        let step = |id| json!({"id":id,"hold":{"kind":"seconds","seconds":1},"transition":{"effect":"cut","duration_ms":0}});
        let preset = Preset::playback(&deck.scenes, &[step(2), step(1)]);
        panel.store_playlist(preset.clone(), &deck.scenes).unwrap();
        panel.bind_room(1, &storage);
        assert_eq!(panel.playlist_copy(&deck.scenes).unwrap(), preset);
        let mut red =
            Editor::with_assets(deck, Ok(ImageStore::new(&background::root()))).independent();
        let leases = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
        let addrs = leases
            .each_ref()
            .map(|x| x.local_addr().unwrap().to_string());
        drop(leases);
        let mut wide = listen(&dir, &addrs[0], "wide");
        let mut tall = listen(&dir, &addrs[1], "tall");
        panel.destinations = vec![
            destination(&addrs[0], Canvas::Landscape),
            destination(&addrs[1], Canvas::Portrait),
        ];
        panel.profile.rate = rate;
        panel.open = true;
        begin(&mut panel, &red);
        let first = wait(current(&panel), |s| {
            s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1500
                && s["destinations"]
                    .as_array()
                    .is_some_and(|d| d.len() == 2 && d.iter().all(|v| v["state"] == "sending"))
        });
        let session = first["session_id"].as_str().unwrap();
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let click = |p: &mut Panel, e: &mut Editor, label: &str| {
            preload::click_in(&ctx, p, e, label, &["studio-check"])
        };
        assert_eq!(first["scene"]["playlist_clock"], true);
        for button in ["场景轮播", "定时开始轮播", "填入 5 秒后", "核对轮播…"] {
            click(&mut panel, &mut red, button);
        }
        assert!(state(&current(&panel).state().snapshot).is_null());
        thread::sleep(Duration::from_millis(1150));
        click(&mut panel, &mut red, "确认定时轮播");
        let ready = wait(current(&panel), |s| phase(s) == "ready");
        let upcoming = state(&ready);
        let remaining = upcoming["remaining_ms"].as_u64().unwrap();
        assert!(remaining > 0 && remaining < 5000);
        assert_eq!(ready["scene"]["version"], 0);
        let target = upcoming["event"]["start"]["at"]["unix_seconds"]
            .as_u64()
            .unwrap()
            * 1000;
        assert!(
            crate::production::playlist::summary(&ready)
                .unwrap()
                .contains("指定时刻")
        );
        assert!(
            current(&panel)
                .fixture_command(command(&ready, "pause"))
                .is_err()
        );
        background::detach(&mut panel);
        drop(panel);
        thread::sleep(Duration::from_millis(remaining + 3600));
        let mut panel = background::reopen(&mut red);
        let done = wait(current(&panel), |s| phase(s) == "complete");
        assert_eq!(done["session_id"], session);
        assert_eq!(done["scene"]["version"], 4);
        assert_eq!(done["recording"]["run"], first["recording"]["run"]);
        for i in 0..2 {
            assert_eq!(
                done["destinations"][i]["connection"],
                first["destinations"][i]["connection"]
            );
            assert_eq!(done["destinations"][i]["quality"]["skipped_frames"], 0);
        }
        thread::sleep(Duration::from_millis(1600));
        stop(&mut panel);
        finish(&mut wide);
        finish(&mut tall);
        let audit = events(session);
        let fired = audit
            .iter()
            .filter(|e| e["phase"] == "triggered")
            .collect::<Vec<_>>();
        assert_eq!(fired.len(), 4);
        let start = &fired[0]["start"];
        assert_eq!(start["early"], false);
        let actual = start["fired_unix_ms"].as_u64().unwrap();
        assert!(actual >= target && actual - target < 500);
        let initial = fired[0]["sample_48k"].as_u64().unwrap();
        let cuts = std::array::from_fn(|i| {
            if i != 0 {
                assert!(fired[i].get("start").is_none());
            }
            assert_eq!(fired[i]["sample_48k"], initial + i as u64 * 48000);
            initial + i as u64 * 48000
        });
        let files = movies(&dir);
        assert_eq!(files.len(), 1);
        let origin = |i: usize| {
            first["destinations"][i]["source_origin_ms"]
                .as_u64()
                .unwrap()
                * 48
        };
        let outputs = [
            inspect(&dir.join("wide.flv"), rate, false, origin(0), cuts),
            inspect(&dir.join("tall.flv"), rate, true, origin(1), cuts),
            inspect(&files[0], rate, false, 0, cuts),
        ];
        eprintln!(
            "Timed list evidence {}",
            json!({"fps":rate.fps(),"start":start,"trigger_delay_ms":actual-target,
            "remaining_ms_at_arm":remaining,"background":true,"same_connections":true,
            "pause_denied":true,"cuts_48k":cuts,"outputs":outputs})
        );
    }
}

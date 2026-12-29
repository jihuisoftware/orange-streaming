//! Check the absolute deadline after a delayed confirmation and detach.
use super::*;

fn pixels(file: &Path, rate: Rate, tall: bool, origin: u64, cut: u64) -> Value {
    let placement::Frames {
        size: [w, h],
        counts,
        gaps,
        rgb,
    } = placement::decode(file, rate, tall);
    let step = rate.samples() as u64;
    let mut before = 0;
    let mut after = 0;
    for (i, frame) in rgb.chunks_exact(w * h * 3).enumerate() {
        let offset = (w * h / 2 + w / 2) * 3;
        let c = &frame[offset..offset + 3];
        if ((origin + step / 2) / step + i as u64) * step < cut {
            assert!(c[0] > 145 && c[1] < 75, "early take {i}: {c:?}");
            before += 1;
        } else {
            assert!(c[1] > 145 && c[0] < 75, "late take {i}: {c:?}");
            after += 1;
        }
    }
    assert!(before > 30 && after > 15);
    json!({"tall":tall,"origin_48k":origin,"frames":counts[0],"before":before,"after":after,"aac_packets":counts[1],"max_pts_error_us":gaps})
}

#[test]
#[ignore = "packaged worker, isolated profiles, local recording and two RTMP receivers"]
fn fixed_local_time_switch_runs_detached_and_matches_received_frames() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let (dir, _, mut panel) = prepare(&format!("fixed-{}", rate.fps()));
        let _cleanup = background::Cleanup;
        let red = colour(&dir, 1, [220, 20, 10]);
        let mut green = colour(&dir, 2, [14, 210, 20]);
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
        let first = wait(run(&panel), |s| {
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
        click(&mut panel, &mut green, "预载预览素材");
        let pre = preload::ready(run(&panel));
        assert_eq!(pre["scene"]["preload"]["clock_take"], true);
        let slot = pre["scene"]["preload"]["id"].as_str().unwrap();
        for button in ["指定时刻", "填入 5 秒后", "安排切场…"] {
            click(&mut panel, &mut green, button);
        }
        let target = panel.automatic.reviewed_time().unwrap();
        thread::sleep(Duration::from_millis(1250));
        click(&mut panel, &mut green, "确认自动切场");
        let armed = wait(run(&panel), |s| {
            s["scene"]["automatic"]["event"]["phase"] == "armed"
        });
        let plan = &armed["scene"]["automatic"];
        assert_eq!(plan["event"]["trigger"]["unix_seconds"], target / 1000);
        let remaining = plan["remaining_ms"].as_u64().unwrap();
        assert!(remaining > 0 && remaining < 4900);
        assert!(
            crate::production::automation::summary(&armed)
                .unwrap()
                .contains("指定时刻")
        );
        background::detach(&mut panel);
        drop(panel);
        thread::sleep(Duration::from_millis(remaining + 750));
        let mut other = colour(&dir, 1, [12, 32, 211]);
        let mut panel = background::reopen(&mut other);
        let done = wait(run(&panel), |s| {
            s["scene"]["automatic"]["event"]["phase"] == "applied"
        });
        assert_eq!(done["session_id"], session);
        assert_eq!(done["scene"]["id"], 2);
        let e = &done["scene"]["automatic"]["event"];
        let expected = e["triggered_48k"].as_u64().unwrap();
        assert_eq!(expected % rate.samples() as u64, 0);
        let observed = e["triggered_unix_ms"].as_u64().unwrap();
        assert!(observed >= target && observed - target < 500);
        assert_eq!(e["early"], false);
        assert_eq!(done["scene"]["sample_48k"], expected);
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
        let audit = events(session, &[slot]);
        assert_eq!(audit.len(), 3);
        for (i, phase) in ["armed", "triggered", "applied"].iter().enumerate() {
            assert_eq!(audit[i]["phase"], *phase);
            assert_eq!(audit[i]["trigger"]["unix_seconds"], target / 1000);
            if i > 0 {
                assert_eq!(audit[i]["triggered_unix_ms"], observed);
            }
        }
        let files = movies(&dir);
        assert_eq!(files.len(), 1);
        let origin = |i: usize| {
            first["destinations"][i]["source_origin_ms"]
                .as_u64()
                .unwrap()
                * 48
        };
        let outputs = [
            pixels(&dir.join("wide.flv"), rate, false, origin(0), expected),
            pixels(&dir.join("tall.flv"), rate, true, origin(1), expected),
            pixels(&files[0], rate, false, 0, expected),
        ];
        eprintln!(
            "Local clock evidence {}",
            json!({"fps":rate.fps(),"trigger_delay_ms":observed-target,"remaining_ms_at_arm":remaining,"events":audit,
        "background":true,"same_connections":true,"outputs":outputs})
        );
    }
}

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
    for (i, pair) in cuts.windows(2).enumerate() {
        assert_eq!(spans[i + 1] as u64 * step, pair[1] - pair[0]);
    }
    json!({"tall":tall,"origin_48k":origin,"frames":counts[0],"spans":spans,"aac_packets":counts[1],"max_pts_error_us":gaps})
}
#[test]
#[ignore = "packaged studio, isolated profiles, recording and two local RTMP receivers"]
fn scheduled_playlist_runs_two_rounds_after_studio_detaches() {
    scheduled_rounds(Trial::Timed);
}

#[test]
#[ignore = "packaged workers, local MP4 and two loopback receivers"]
fn operator_holds_survive_detachment_and_require_a_fresh_release_each_round() {
    scheduled_rounds(Trial::Manual);
}

#[test]
#[ignore = "packaged workers, local MP4 and two loopback receivers"]
fn retimed_visits_change_both_outputs_and_restore_the_next_round() {
    scheduled_rounds(Trial::Retime);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Trial {
    Timed,
    Manual,
    Retime,
}

fn scheduled_rounds(trial: Trial) {
    let operator = trial == Trial::Manual;
    let retime = trial == Trial::Retime;
    let seconds = if retime { 3 } else { 1 };
    for rate in [Rate::Fps25, Rate::Fps30] {
        let (dir, _, mut panel) =
            prepare(&format!("clock-list-{operator}-{retime}-{}", rate.fps()));
        let _cleanup = background::Cleanup;
        let storage = dir.join("settings");
        fs::create_dir(&storage).unwrap();
        panel.bind_room(1, &storage);
        let mut deck = Deck::default();
        deck.scenes[0] = slide(1, [210, 21, 16]);
        deck.scenes[1] = slide(2, [12, 211, 34]);
        let step = |id| json!({"id":id,"hold":{"kind":"seconds","seconds":seconds},"transition":{"effect":"cut","duration_ms":0}});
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
        click(&mut panel, &mut red, "场景轮播");
        if operator {
            assert_eq!(first["scene"]["playlist_operator"], true);
            click(&mut panel, &mut red, "等待手动切场");
            click(&mut panel, &mut red, "保存本房间轮播");
            assert_eq!(
                Preset::read_room(&storage)
                    .unwrap()
                    .unwrap()
                    .minimum_room_reader(),
                "0.2.181"
            );
        }
        for button in ["定时开始轮播", "填入 5 秒后", "核对轮播…"] {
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
        if retime {
            let first_hold = wait(current(&panel), |s| {
                s["scene"]["version"] == 1 && phase(s) == "ready"
            });
            let mut stale = command(&first_hold, "next");
            stale["operation"] = json!({"retime":{"seconds":5}});
            click(&mut panel, &mut red, "+1 秒");
            let extended = wait(current(&panel), |s| phase(s) == "retimed");
            assert_eq!(state(&extended)["event"]["wait"]["seconds"], 4);
            assert!(current(&panel).fixture_command(stale.clone()).is_err());
            wait(current(&panel), |s| {
                s["scene"]["version"] == 2 && phase(s) == "ready"
            });
            assert!(current(&panel).fixture_command(stale).is_err());
            click(&mut panel, &mut red, "−1 秒");
            let shortened = wait(current(&panel), |s| phase(s) == "retimed");
            assert_eq!(state(&shortened)["event"]["wait"]["seconds"], 2);
            assert_eq!(Preset::read_room(&storage).unwrap().unwrap(), preset);
        }
        background::detach(&mut panel);
        drop(panel);
        thread::sleep(Duration::from_millis(if retime {
            2850
        } else {
            remaining + 3600
        }));
        let mut panel = background::reopen(&mut red);
        if retime {
            let again = wait(current(&panel), |s| {
                s["scene"]["version"] == 3 && phase(s) == "ready"
            });
            assert_eq!(state(&again)["hold_window"]["current_seconds"], 3);
            assert_eq!(state(&again)["event"]["round"], 2);
        }
        if operator {
            let first_hold = wait(current(&panel), |s| {
                phase(s) == "ready" && state(s)["ready"] == true
            });
            assert_eq!(first_hold["scene"]["version"], 1);
            assert_eq!(first_hold["scene"]["id"], 2);
            assert!(state(&first_hold)["remaining_ms"].is_null());
            assert!(
                crate::production::playlist::summary(&first_hold)
                    .unwrap()
                    .contains("等待手动切场")
            );
            let stale = command(&first_hold, "release");
            assert!(
                current(&panel)
                    .fixture_command(command(&first_hold, "next"))
                    .is_err()
            );
            click(&mut panel, &mut red, "暂停轮播");
            let paused = wait(current(&panel), |s| phase(s) == "paused");
            assert!(
                current(&panel)
                    .fixture_command(command(&paused, "release"))
                    .is_err()
            );
            click(&mut panel, &mut red, "继续轮播");
            wait(current(&panel), |s| phase(s) == "resumed");
            assert!(current(&panel).fixture_command(stale).is_err());
            let old = command(&current(&panel).state().snapshot, "release");
            click(&mut panel, &mut red, "确认切入下一项");
            let again = wait(current(&panel), |s| {
                s["scene"]["version"] == 3 && phase(s) == "ready"
            });
            assert_eq!(state(&again)["event"]["round"], 2);
            assert!(current(&panel).fixture_command(old).is_err());
            thread::sleep(Duration::from_millis(1480));
            assert_eq!(current(&panel).state().snapshot["scene"]["version"], 3);
            click(&mut panel, &mut red, "确认切入下一项");
        }
        let done = wait(current(&panel), |s| phase(s) == "complete");
        assert_eq!(done["session_id"], session);
        let lanes = done["programme"]["encoder_health"].as_array().unwrap();
        if let [a, b] = lanes.as_slice() {
            let timing = |lane: &Value| {
                let t = &lane["timing"];
                (
                    t["reused"].as_u64().unwrap_or(0),
                    t["replies"].as_u64().unwrap_or(0),
                    t["hardware"].as_bool(),
                    t["peak"]["dispatch_us"].as_u64().unwrap_or(0),
                )
            };
            let (ra, na, ha, da) = timing(a);
            let (rb, nb, hb, db) = timing(b);
            let accelerated = ha.zip(hb).map_or(-1, |(l, r)| i32::from(l) + i32::from(r));
            let reentries = |lane: &Value| lane["timing"]["reentries"].as_u64().unwrap_or(0);
            eprintln!(
                "Receiver encoder work {} {} {} {} {} {}{}",
                rate.fps(),
                ra + rb,
                na + nb,
                accelerated,
                da.max(db),
                reentries(a) + reentries(b),
                super::super::deferred::observation::opening(&done)
            );
        }
        assert_eq!(done["scene"]["version"], 4);
        assert_eq!(done["recording"]["run"], first["recording"]["run"]);
        for i in 0..2 {
            assert_eq!(
                done["destinations"][i]["connection"],
                first["destinations"][i]["connection"]
            );
            let quality = &done["destinations"][i]["quality"];
            if quality["skipped_frames"] != 0 {
                let max = |key: &str| {
                    done["programme"]["encoder_health"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|lane| lane.pointer(key)?.as_u64())
                        .max()
                        .unwrap_or_default()
                };
                let skips = quality["skipped_frames"].as_i64().unwrap_or(-1);
                let lag = quality["lagged_packets"].as_i64().unwrap_or(-1);
                let peak = lanes
                    .iter()
                    .map(|lane| &lane["timing"]["peak"])
                    .max_by_key(|p| p["encode_us"].as_u64());
                let phases = peak
                    .and_then(|p| serde_json::from_value::<[u32; 3]>(p["phases_us"].clone()).ok())
                    .map(|[pixels, submit, wait]| format!(" vt {pixels} {submit} {wait}"))
                    .unwrap_or_default();
                eprintln!(
                    "Receiver frame gap {} {i} {skips} {lag} {} {} {}{phases}",
                    rate.fps(),
                    max("/skipped"),
                    max("/timing/late"),
                    peak.and_then(|p| p["encode_us"].as_u64())
                        .unwrap_or_default()
                );
            }
            assert_eq!(quality["skipped_frames"], 0);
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
            let sample = fired[i]["sample_48k"].as_u64().unwrap();
            if retime {
                assert_eq!(sample, initial + [0, 4, 6, 9][i] * 48000u64);
            } else if !operator {
                assert_eq!(sample, initial + i as u64 * 48000);
            }
            sample
        });
        let changes = audit
            .iter()
            .filter(|e| e["phase"] == "retimed")
            .collect::<Vec<_>>();
        if retime {
            assert_eq!(changes.len(), 2);
            for (i, event) in changes.iter().enumerate() {
                assert_eq!(event["retimed_from"], 3);
                assert_eq!(event["wait"]["seconds"], [4, 2][i]);
                assert_eq!(fired[i + 1]["wait"], event["wait"]);
                assert!(fired[i + 1].get("retimed_from").is_none());
            }
            assert_eq!(fired[3]["wait"]["seconds"], 3);
        }
        if operator {
            assert!(cuts[1] - cuts[0] > 2 * 48000 && cuts[3] - cuts[2] > 48000);
            assert_eq!(cuts[2] - cuts[1], 48000);
            let releases = audit
                .iter()
                .filter(|e| e["phase"] == "released")
                .collect::<Vec<_>>();
            assert_eq!(releases.len(), 2);
            for (i, event) in releases.iter().enumerate() {
                assert_eq!(event["wait"]["kind"], "operator");
                assert_eq!(event["round"], i + 1);
                assert_eq!(event["index"], 2);
                let when = event["sample_48k"].as_u64().unwrap();
                assert!(when >= cuts[i * 2] && when <= cuts[i * 2 + 1]);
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
            inspect(&dir.join("wide.flv"), rate, false, origin(0), cuts),
            inspect(&dir.join("tall.flv"), rate, true, origin(1), cuts),
            inspect(&files[0], rate, false, 0, cuts),
        ];
        eprintln!(
            "{} {}",
            if retime {
                "Retimed list evidence"
            } else if operator {
                "Operator hold evidence"
            } else {
                "Timed list evidence"
            },
            json!({"manual":operator,"retimed":changes.len(),"releases":audit.iter().filter(|e|e["phase"]=="released").count(),"fps":rate.fps(),"start":start,"trigger_delay_ms":actual-target,
            "remaining_ms_at_arm":remaining,"background":true,"same_connections":true,
            "pause_denied":true,"cuts_48k":cuts,"outputs":outputs})
        );
    }
}

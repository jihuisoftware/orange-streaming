//! Exercise a real nested relay and a second orientation on separate local
//! sockets. A confirmed reconnect should replace exactly one sender.
use super::*;
use orange_program::video::Rate;

fn offer(s: &Value, i: usize) -> i64 {
    let d = &s["destinations"][i];
    assert_eq!(d["state"], "sending");
    assert_eq!(d["enabled"], true);
    assert_eq!(d["reconnect_for"], d["connection"]);
    d["connection"].as_i64().unwrap()
}
fn reconnect(id: &str, connection: i64) -> Value {
    json!({"command":"reconnect_output","id":id,"connection":connection})
}
fn next(p: &Panel, i: usize, old: i64) -> Value {
    wait(run(p), |s| {
        let d = &s["destinations"][i];
        d["reconnect_for"].as_i64().is_some_and(|c| c > old) && watch::connection(d).is_some()
    })
}
fn verify_history(room: i64, session: &str, index: usize, old: i64, current: i64) -> Value {
    let root = background::root();
    let record = orange_sessions::record(&root, room, session).unwrap();
    let lane = &record.outputs[index];
    assert_eq!(record.lost, 0);
    assert_eq!(record.recordings.len(), 1);
    assert!(record.recordings[0].complete);
    assert_eq!(lane.connections.total, 2);
    let paths = lane
        .connections
        .recent
        .iter()
        .map(|link| link.network.unwrap())
        .collect::<Vec<_>>();
    assert!(
        paths
            .iter()
            .all(|p| !p.ipv6 && p.attempts == 1 && p.selected == 1)
    );
    assert_eq!(lane.connections.recent[1].connection, old);
    assert_eq!(lane.connections.recent[0].connection, current);
    assert!(lane.connections.recent[0].controlled.is_none());
    assert!(
        lane.connections.recent[1].closed_ms.unwrap()
            <= lane.connections.recent[0].first_report_ms.unwrap()
    );
    if index == 1 {
        assert!(lane.connections.recent[1].controlled.is_some());
        assert_eq!(record.outputs[0].connections.total, 1);
        assert!(record.outputs[0].interruptions.is_empty());
    }
    assert_eq!(lane.interruptions.len(), 1);
    let gap = &lane.interruptions[0];
    assert_eq!(gap.operator_connection, Some(old));
    assert!(gap.was_sending && gap.end_ms.is_some());
    assert!(gap.connect_ms.is_some() && gap.keyframe_wait_ms.is_some());
    assert_eq!(gap.retries, lane.retries);
    let mut raw = vec![];
    orange_sessions::export(&root, room, session, &mut raw).unwrap();
    let log = String::from_utf8(raw).unwrap();
    assert!(
        !log.contains("127.0.0.1") && !log.contains("stream_key") && !log.contains("control_token")
    );
    let rows = log
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        rows.iter()
            .filter(|r| r["kind"] == "manual_reconnect" && r["connection"] == old)
            .count(),
        1
    );
    assert_eq!(
        rows.iter()
            .filter(|r| r["type"] == "output_interruption"
                && r["stats"]["operator_connection"] == old
                && r["stats"]["outcome"] == "resumed")
            .count(),
        1
    );
    assert!(
        rows.iter()
            .filter(|r| r["type"] == "output_connection")
            .all(|r| r["stats"]["network"]["attempts"] == 1)
    );
    json!({"from":old,"to":current,"paths":paths,"gap_ms":gap.end_ms.unwrap()-gap.start_ms,"retries":gap.retries,
        "handshake_ms":gap.connect_ms,"keyframe_ms":gap.keyframe_wait_ms})
}
fn check_video(dir: &std::path::Path, rate: Rate, portrait: bool) -> Vec<Value> {
    movies(dir).iter().map(|file|{
        let probe=Command::new(path("FFMPEG_BIN").join(format!("ffprobe{}",std::env::consts::EXE_SUFFIX)))
            .args(["-v","error","-select_streams","v:0","-show_entries","stream=width,height:packet=pts_time,flags","-of","json"])
            .arg(file).output().unwrap();
        assert!(probe.status.success());
        let data:Value=serde_json::from_slice(&probe.stdout).unwrap();
        assert_eq!(data["streams"][0]["width"],if portrait{720}else{1280});
        assert_eq!(data["streams"][0]["height"],if portrait{1280}else{720});
        let packets=data["packets"].as_array().unwrap();
        assert!(packets.len()>40 && packets[0]["flags"].as_str().unwrap().contains('K'));
        let pts=|v:&Value|v["pts_time"].as_str().unwrap().parse::<f64>().unwrap();
        let start=pts(&packets[0]);
        let worst=packets.iter().enumerate().map(|(i,v)|(pts(v)-start-i as f64/rate.fps() as f64).abs()).fold(0.,f64::max);
        assert!(worst<0.002,"video gap {worst}");
        json!({"frames":packets.len(),"keyframe_first":true,"error_us":(worst*1e6).round() as u64})
    }).collect()
}

#[test]
#[ignore = "four isolated packaged workers, local RTMP and FFprobe"]
fn restart_one_live_publisher_without_restarting_the_studio_or_relay() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        let name = |prefix: &str| format!("relink-{prefix}-{}", rate.fps());
        let (dir, mut editor, mut main) = prepare(&name("main"));
        let (mut onward, out) = ReceiverDesk::plan(&name("onward"), 4, Canvas::Landscape, None);
        let (mut wide, a) = ReceiverDesk::plan(&name("wide"), 2, Canvas::Landscape, Some(out));
        let (mut tall, b) = ReceiverDesk::plan(&name("tall"), 3, Canvas::Portrait, None);
        main.open = true;
        main.destinations = vec![a, b];
        main.profile.rate = rate;
        main.defer_publish = true;
        begin(&mut main, &editor);
        let idle = review_state(&main, 0, 900);
        assert!(idle["destinations"][0]["reconnect_for"].is_null());
        assert!(
            run(&main)
                .fixture_command(reconnect("target-1", 1))
                .is_err()
        );
        wide.listen();
        tall.listen();
        onward.listen();
        run(&main)
            .fixture_command(edit(&idle, &["target-1", "target-2"]))
            .unwrap();
        let first = wait(run(&main), |s| {
            s["destinations"].as_array().is_some_and(|ds| {
                ds.len() == 2 && ds.iter().all(|d| d["reconnect_for"].is_number())
            })
        });
        let healthy = offer(&first, 0);
        let old = offer(&first, 1);
        let input = review_state(&wide.panel, 0, 1400);
        click(&mut wide.panel, &mut wide.editor, "选择推流目标");
        click(&mut wide.panel, &mut wide.editor, "全选目标");
        click(&mut wide.panel, &mut wide.editor, "确认开始所选推流");
        let relayed = sending(&wide.panel, 1);
        let relay_old = offer(&relayed, 0);
        onward.recorded(2100);
        assert!(
            run(&main)
                .fixture_command(reconnect("target-1", old))
                .is_err()
        );
        let request_id = nonce().unwrap();
        run(&main).fixture_command(json!({"command":"viewer_check","check":{"request_id":request_id,
            "destination":"target-2","connection":old,"receiver":"controlled_receiver","picture":true,"sound":true}})).unwrap();
        wait(run(&main), |s| {
            s["destinations"][1]["viewing"][0]["check"]["request_id"] == request_id
        });
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let press = |p: &mut Panel, e: &mut Editor, label: &str| {
            preload::click_in(&ctx, p, e, label, &["studio-check"])
        };
        press(&mut main, &mut editor, "重连目标 2…");
        press(&mut main, &mut editor, "取消重连");
        assert_eq!(offer(&run(&main).state().snapshot, 1), old);
        press(&mut main, &mut editor, "重连目标 2…");
        let started = Instant::now();
        press(&mut main, &mut editor, "确认重连目标 2");
        let after = next(&main, 1, old);
        let tall_sent_ms = started.elapsed().as_millis();
        let replacement = offer(&after, 1);
        assert!(after["destinations"][1]["viewing"].is_null());
        assert_eq!(offer(&after, 0), healthy);
        assert_eq!(
            after["publication"]["revision"],
            first["publication"]["revision"]
        );
        assert!(
            run(&main)
                .fixture_command(reconnect("target-2", old))
                .is_err()
        );
        press(&mut wide.panel, &mut wide.editor, "重连目标 1…");
        let started = Instant::now();
        press(&mut wide.panel, &mut wide.editor, "确认重连目标 1");
        let relay_back = next(&wide.panel, 0, relay_old);
        let relay_sent_ms = started.elapsed().as_millis();
        assert_eq!(relay_back["ingest"]["connections"], 1);
        assert_eq!(relay_back["recording"]["run"], input["recording"]["run"]);
        let relay_new = offer(&relay_back, 0);
        for sink in [&tall, &onward] {
            wait(run(&sink.panel), |s| {
                s["ingest"]["connections"] == 2
                    && s["ingest"]["video_packets"]
                        .as_u64()
                        .is_some_and(|n| n >= 64)
            });
        }
        let end = run(&main).state().snapshot;
        assert_eq!(offer(&end, 0), healthy);
        assert_eq!(offer(&end, 1), replacement);
        assert_eq!(end["recording"]["run"], first["recording"]["run"]);
        assert_eq!(end["session_id"], first["session_id"]);
        assert!(duration(&end) > duration(&first) + 3000);
        assert!(tall_sent_ms < 30000 && relay_sent_ms < 30000);
        stop(&mut main);
        wide.idle(1);
        tall.idle(2);
        onward.idle(2);
        let wide_files = wide.finish(1);
        let tall_files = tall.finish(2);
        let onward_files = onward.finish(2);
        let local = inspect(&dir, 1);
        let main_history = verify_history(
            1,
            first["session_id"].as_str().unwrap(),
            1,
            old,
            replacement,
        );
        let relay_history = verify_history(
            2,
            input["session_id"].as_str().unwrap(),
            0,
            relay_old,
            relay_new,
        );
        let clocks = [
            check_video(&dir, rate, false),
            check_video(&wide.dir, rate, false),
            check_video(&tall.dir, rate, true),
            check_video(&onward.dir, rate, false),
        ];
        eprintln!(
            "Manual reconnect evidence {}",
            json!({"fps":rate.fps(),"studio":main_history,"relay":relay_history,
            "clocks":clocks,"local":local,"wide":wide_files,"portrait":tall_files,"onward":onward_files,
            "healthy_connection":healthy,"healthy_continuous":true,"tall_sent_ms":tall_sent_ms,"relay_sent_ms":relay_sent_ms,
            "stale_rejected":true,"verification_cleared":true,"selection_preserved":true})
        );
    }
}

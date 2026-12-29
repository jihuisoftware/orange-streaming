//! Check the sampling decision against the received pixels and a clean copy.
use super::*;
use orange_program::video::watch::{Event, Kind, Output};

fn measure(file: &Path, rate: Rate, origin: u64, cut: u64, tall: bool, green: bool) -> Value {
    let placement::Frames {
        size: [w, h],
        counts,
        gaps,
        rgb,
    } = placement::decode(file, rate, tall);
    let mut before = 0;
    let mut after = 0;
    for (i, frame) in rgb.chunks_exact(w * h * 3).enumerate() {
        let next = origin + i as u64 * rate.samples() as u64 >= cut;
        let center = 3 * (w * h / 2 + w / 2);
        let c = &frame[center..center + 3];
        if next {
            assert!(c[2] > 165 && c[1] < 80, "new frame {i}: {c:?}");
            after += 1;
        } else {
            if green {
                assert!(c[1] > 140 && c[2] < 80, "poster {i}: {c:?}");
            } else {
                assert!(c.iter().all(|&v| v < 20), "black {i}: {c:?}");
            }
            before += 1;
        }
    }
    assert!(before >= rate.fps() * 3 && after > 20);
    json!({"size":[w,h],"origin_48k":origin,"frames":counts[0],"aac_packets":counts[1],"before":before,"after":after,"green":green,"max_pts_error_us":gaps})
}

fn watch(s: &Value) -> &Value {
    &s["mix"]["picture_watch"]
}

fn run(rate: Rate) -> Value {
    let (dir, _, mut panel) = prepare(&format!("picture-watch-{}", rate.fps()));
    let _cleanup = background::Cleanup;
    let mut main = Scene::new(1, "Main".into());
    main.add(Input::Solid { rgb: [0; 3] }).unwrap();
    main.add(Input::Solid { rgb: [21, 196, 50] }).unwrap();
    main.layers[1].overlay = true;
    main.layers[1].portrait.visible = false;
    let mut back = Scene::new(2, "Blue".into());
    back.add(Input::Solid { rgb: [15, 45, 215] }).unwrap();
    let mut deck = Deck::default();
    deck.scenes[0] = main;
    deck.scenes[1] = back;
    let mut desk = PlacementDesk::with_deck(&background::root(), deck);
    desk.draw(vec![]);
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = ports
        .each_ref()
        .map(|s| s.local_addr().unwrap().to_string());
    drop(ports);
    panel.destinations = vec![
        destination(&a, Canvas::Landscape),
        destination(&b, Canvas::Portrait),
    ];
    panel.profile.rate = rate;
    panel.open = true;
    panel.recording.as_mut().unwrap().clean = true;
    panel.recording.as_mut().unwrap().canvas = Some(Canvas::Landscape);
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    begin(&mut panel, &desk.editor);
    let first = wait(panel.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1300
            && s["destinations"]
                .as_array()
                .is_some_and(|d| d.len() == 2 && d.iter().all(|o| o["state"] == "sending"))
    });
    assert_eq!(first["recording"]["clean"], true);
    let session = first["session_id"].as_str().unwrap();
    assert_eq!(watch(&first)["lanes"][0]["phase"], "off");
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let click = |p: &mut Panel, desk: &mut PlacementDesk, label: &str| {
        preload::click_in(&ctx, p, &mut desk.editor, label, &["studio-check"]);
    };
    click(&mut panel, &mut desk, "画面提醒");
    click(&mut panel, &mut desk, "黑屏或静止");
    wait(panel.active.as_ref().unwrap(), |s| {
        watch(s)["revision"] == 1
    });
    click(&mut panel, &mut desk, "3 秒");
    wait(panel.active.as_ref().unwrap(), |s| {
        watch(s)["revision"] == 2
    });
    for (expected, output) in [(2, "portrait"), (3, "recording")] {
        let command = json!({"command":"picture_watch","edit":{"action":"set","output":output,"expected":expected,"mode":"black","seconds":3}});
        panel
            .active
            .as_ref()
            .unwrap()
            .fixture_command(command.clone())
            .unwrap();
        assert!(
            panel
                .active
                .as_ref()
                .unwrap()
                .fixture_command(command)
                .is_err()
        );
    }
    background::detach(&mut panel);
    drop(panel);
    thread::sleep(Duration::from_millis(3400));
    let mut panel = background::reopen(&mut desk.editor);
    panel.open = true;
    let raised = wait(panel.active.as_ref().unwrap(), |s| {
        watch(s)["lanes"]
            .as_array()
            .is_some_and(|a| a.len() == 3 && a.iter().all(|l| l["phase"] == "alert"))
    });
    assert_eq!(raised["session_id"], session);
    assert_eq!(raised["mix"]["version"], first["mix"]["version"]);
    let header = crate::production::dashboard::headline(&raised);
    assert!(
        header.1
            && header.0.contains("横屏推流画面静止")
            && header.0.contains("竖屏推流疑似黑屏")
            && header.0.contains("录像疑似黑屏")
    );
    click(&mut panel, &mut desk, "已核对 · 横屏推流");
    wait(panel.active.as_ref().unwrap(), |s| {
        watch(s)["lanes"][0]["phase"] == "acknowledged"
    });
    desk.click("Blue");
    preload::click(&mut panel, &mut desk.editor, "预载预览素材");
    assert_eq!(
        preload::ready(panel.active.as_ref().unwrap())["scene"]["version"],
        0
    );
    press(&mut panel, &mut desk.editor, egui::Key::F9, true);
    let cut = wait(panel.active.as_ref().unwrap(), |s| {
        s["scene"]["id"] == 2 && s["scene"]["pending"] == false
    });
    assert_eq!(cut["scene"]["version"], 1);
    let at = cut["scene"]["sample_48k"].as_u64().unwrap();
    thread::sleep(Duration::from_millis(1850));
    let done = panel.active.as_ref().unwrap().state().snapshot;
    assert_eq!(done["recording"]["state"], "recording");
    for i in 0..2 {
        assert_eq!(
            first["destinations"][i]["connection"],
            done["destinations"][i]["connection"]
        );
        assert_eq!(done["destinations"][i]["quality"]["retries"], 0);
    }
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |i: usize| {
        first["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    };
    assert!(
        !crate::production::dashboard::headline(&done)
            .0
            .contains("疑似黑屏")
    );
    let outputs = [
        measure(&dir.join("wide.flv"), rate, origin(0), at, false, true),
        measure(&dir.join("tall.flv"), rate, origin(1), at, true, false),
        measure(&files[0], rate, 0, at, false, false),
    ];
    let mut log = vec![];
    orange_sessions::export(&background::root(), 1, session, &mut log).unwrap();
    let text = std::str::from_utf8(&log).unwrap();
    assert!(!text.contains("studio-check"));
    let events: Vec<Event> = text
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter_map(|v| v.get("picture_watch").cloned())
        .map(|v| serde_json::from_value(v).unwrap())
        .collect();
    assert_eq!(events.len(), 7, "{events:?}");
    for output in [Output::Landscape, Output::Portrait, Output::Recording] {
        let rows = events
            .iter()
            .filter(|e| e.output == output)
            .collect::<Vec<_>>();
        assert!(
            rows.iter()
                .all(|e| e.valid() && e.black == (output != Output::Landscape))
        );
        assert_eq!(rows[0].kind, Kind::Opened);
        assert_eq!(rows[0].at_48k - rows[0].since_48k, 144000);
        if output == Output::Landscape {
            assert_eq!(rows[1].kind, Kind::Acknowledged);
        }
        let last = rows.last().unwrap();
        assert_eq!(last.kind, Kind::Recovered);
        assert_eq!(last.at_48k, at);
    }
    json!({"fps":rate.fps(),"cut_48k":at,"events":events,"outputs":outputs,"same_connections":true,"background":true,"clean_recording":true})
}

#[test]
#[ignore = "packaged workers, two RTMP receivers, clean recording and FFmpeg"]
fn picture_alerts_distinguish_both_canvases_and_the_clean_recorder() {
    for rate in [Rate::Fps25, Rate::Fps30] {
        eprintln!("Picture watch evidence {}", run(rate));
    }
}

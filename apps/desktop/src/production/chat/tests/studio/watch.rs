//! A real one-minute cycle through the two local provider fixtures. No
//! credentials, accounts, platform receivers or physical devices are involved.
use super::*;
use orange_youtube::broadcast::State;

fn draw(
    ctx: &egui::Context,
    panel: &mut Panel,
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Pos2)> {
    let run = panel.active.as_ref().unwrap();
    let s = run.state().snapshot;
    panel.chat.tick(&s, run);
    ctx.run(
        egui::RawInput {
            events,
            focused: true,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1300., 1600.),
            )),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                panel.chat.status_summary(ui);
                panel.chat.show(ui, &s, run, None);
            });
        },
    )
    .shapes
    .into_iter()
    .filter_map(|item| {
        if let egui::Shape::Text(line) = item.shape {
            let rect = line.visual_bounding_rect().intersect(item.clip_rect);
            if rect.is_positive() {
                return Some((line.galley.job.text.clone(), rect.center()));
            }
        }
        None
    })
    .collect()
}

fn click(ctx: &egui::Context, panel: &mut Panel, label: &str) {
    for _ in 0..3 {
        draw(ctx, panel, vec![]);
    }
    let pos = draw(ctx, panel, vec![])
        .into_iter()
        .find_map(|(title, p)| title.starts_with(label).then_some(p))
        .unwrap_or_else(|| panic!("missing control {label}"));
    for pressed in [true, false] {
        draw(
            ctx,
            panel,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
}

fn checked_frames(file: &std::path::Path) -> usize {
    let out =
        Command::new(path("FFMPEG_BIN").join(format!("ffprobe{}", std::env::consts::EXE_SUFFIX)))
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_packets",
                "-show_entries",
                "packet=dts_time",
                "-of",
                "json",
            ])
            .arg(file)
            .output()
            .unwrap();
    assert!(out.status.success());
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    let packets = data["packets"].as_array().unwrap();
    assert!(packets.len() >= 1500);
    let stamp = |v: &Value| v["dts_time"].as_str().unwrap().parse::<f64>().unwrap();
    let step = stamp(&packets[1]) - stamp(&packets[0]);
    assert!((step - 0.04).abs() < 0.002);
    assert!(
        packets
            .windows(2)
            .all(|pair| (stamp(&pair[1]) - stamp(&pair[0]) - 0.04).abs() < 0.002)
    );
    packets.len()
}

fn report(desk: &Desk, target: usize) -> Option<status::Report> {
    desk.sources[&target].feed.as_ref().unwrap().check.current()
}

#[test]
#[ignore = "two platform fixtures, actual one-minute cadence, packaged worker and loopback receivers"]
fn automatic_broadcast_checks_stay_scoped_during_a_live_recording() {
    let (dir, editor, mut panel) = prepare("platform-watch");
    let mut wide = add_target(
        &dir,
        &mut panel,
        Platform::Youtube,
        Canvas::Landscape,
        "youtube",
    );
    let mut tall = add_target(
        &dir,
        &mut panel,
        Platform::Twitch,
        Canvas::Portrait,
        "twitch",
    );
    begin(&mut panel, &editor);
    let live = wait(panel.active.as_ref().unwrap(), |s| {
        connection(s, 1).is_some()
            && connection(s, 2).is_some()
            && s["recording"]["state"] == "recording"
    });
    let links = [1, 2].map(|n| connection(&live, n).unwrap());
    let youtube = Service::new(false);
    let twitch = crate::production::chat::twitch::tests::Service::new(false);
    let a = panel.chat.sources.get_mut(&1).unwrap();
    a.video = super::super::contract::VIDEO.into();
    a.connect(youtube.subscribe());
    let b = panel.chat.sources.get_mut(&2).unwrap();
    b.login = "owner".into();
    b.connect(twitch.subscribe());
    pump(&mut panel, |d, _| {
        d.sources
            .values()
            .all(|s| s.reading && s.inbox.pending.len() == 2)
    });
    let queries = || {
        [
            youtube.flags.lookups.load(Ordering::SeqCst),
            twitch.flags.lookups.load(Ordering::SeqCst),
        ]
    };
    assert_eq!(queries(), [0, 0]);
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    click(&ctx, &mut panel, "观众评论 ·");
    let start = Instant::now();
    click(&ctx, &mut panel, "开始巡检");
    pump(&mut panel, |d, _| {
        report(d, 1) == Some(status::Report::Broadcast(State::Live))
    });
    assert_eq!(queries(), [1, 0]);
    click(&ctx, &mut panel, "目标 2 · Twitch");
    assert_eq!(panel.chat.focused, 2);
    click(&ctx, &mut panel, "开始巡检");
    pump(&mut panel, |d, _| {
        report(d, 2) == Some(status::Report::Broadcast(State::Live))
    });
    assert_eq!(queries(), [1, 1]);
    click(&ctx, &mut panel, "观众评论 ·");
    youtube.flags.ended.store(true, Ordering::SeqCst);
    twitch.flags.offline.store(true, Ordering::SeqCst);
    let first_pages = youtube.flags.pages.load(Ordering::SeqCst);
    let after = pump(&mut panel, |d, s| {
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_secs(78),
            "second cycle missing {:?}",
            queries()
        );
        if elapsed < Duration::from_secs(59) {
            assert_eq!(queries(), [1, 1]);
        }
        for n in [1, 2] {
            assert_eq!(connection(s, n), Some(links[n - 1]));
        }
        assert_eq!(s["recording"]["run"], live["recording"]["run"]);
        assert_eq!(s["recording"]["state"], "recording");
        report(d, 1) == Some(status::Report::Broadcast(State::Ended))
            && report(d, 2) == Some(status::Report::Broadcast(State::Inactive))
    });
    let elapsed = start.elapsed().as_millis();
    assert!(elapsed >= 60000);
    assert_eq!(queries(), [2, 2]);
    let new_pages = youtube.flags.pages.load(Ordering::SeqCst) - first_pages;
    assert!(new_pages > 10);
    let labels = draw(&ctx, &mut panel, vec![]);
    assert!(labels.iter().any(|(s, _)| s.contains("平台显示已结束")));
    assert!(labels.iter().any(|(s, _)| s.contains("平台不再显示直播中")));
    assert!(!labels.iter().any(|(s, _)| s.contains("开始巡检")));
    assert!(
        !panel.chat.sources[&1]
            .feed
            .as_ref()
            .unwrap()
            .check
            .watching()
    );
    assert!(
        panel.chat.sources[&2]
            .feed
            .as_ref()
            .unwrap()
            .check
            .watching()
    );
    click(&ctx, &mut panel, "停止巡检");
    assert!(
        !panel.chat.sources[&2]
            .feed
            .as_ref()
            .unwrap()
            .check
            .watching()
    );
    assert!(
        panel
            .chat
            .sources
            .values()
            .all(|s| s.inbox.pending.len() == 2)
    );
    assert_eq!(after["scene"]["version"], live["scene"]["version"]);
    stop(&mut panel);
    finish(&mut wide);
    finish(&mut tall);
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let frames = [
        dir.join("youtube.flv"),
        dir.join("twitch.flv"),
        files[0].clone(),
    ]
    .map(|p| checked_frames(&p));
    let db = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let session = live["session_id"].as_str().unwrap();
    let record = orange_sessions::record(&db, 1, session).unwrap();
    assert!(
        record.viewing.is_empty() && record.recordings.len() == 1 && record.recordings[0].complete
    );
    let mut bytes = vec![];
    orange_sessions::export(&db, 1, session, &mut bytes).unwrap();
    check_private(&String::from_utf8(bytes).unwrap());
    eprintln!(
        "Broadcast watch evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"elapsed_ms":elapsed,
        "lookups":queries(),"chat_pages_after_first":new_pages,"frames":frames,"same_connections":true,"same_recording":true,
        "alerts_while_collapsed":true,"ended_stopped":true,"inactive_kept":true,"manual_stop":true,"viewing_entries":0,"redacted":true})
    );
}

use super::*;
use crate::{
    production::tests::path,
    programme::captions::live::Panel,
    relay::live_tests::{Session, click, manager},
};
use orange_program::captions::live::{Edit, Settings};

#[test]
#[ignore = "disposable Windows profile, full-screen actor and local Mandarin voice"]
fn windows_presenter_layout_is_opt_in_and_session_scoped() {
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(home, path("LOCALAPPDATA"));
    let mut applied = None;
    for enabled in [true, false] {
        let folder = home.join(if enabled { "on" } else { "off" });
        std::fs::create_dir(&folder).unwrap();
        let m = manager();
        let id = crate::secrets::token().unwrap();
        let session = Launch {
            id: id.clone(),
            room_id: 1,
            revision: 1,
            title: "Live controls".into(),
            actor_key: "orange-duck".into(),
        };
        let source = StartSource::Actor(Box::new(NativeStart {
            asset: orange_avatar::Asset::Builtin {
                id: "orange-duck".into(),
            },
            name: "小橘".into(),
            opening: String::new(),
            rundown: serde_json::from_value(
                json!({"show_captions":enabled,"items":[{"kind":"product","title":"宠物街",
            "text":"欢迎来到宠物街，今天和大家一起看看小猫们的午后生活。".repeat(4)}]}),
            )
            .unwrap(),
        }));
        let recording: Recording = serde_json::from_value(
            json!({"directory":folder,"canvas":"landscape","container":"mp4","segment_seconds":60}),
        )
        .unwrap();
        m.start(
            vec![],
            source,
            Some(session),
            Some(recording),
            Some(Mix::default()),
            None,
        )
        .unwrap()
        .unwrap();
        let mut run = Session(&m, id.clone());
        let s = run.wait(|s| {
            s.rundown["state"] == "playing"
                && s.recording["duration_ms"].as_u64().is_some_and(|v| v > 900)
        });
        if enabled {
            let state = s.live_captions.unwrap();
            assert_eq!(state.revision, 0);
            let mut desk = Panel::default();
            let ctx = egui::Context::default();
            let mut tap = |label| {
                click(label, |events| {
                    let mut result = None;
                    let frame = ctx.run(
                        egui::RawInput {
                            events,
                            focused: true,
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(940., 1280.),
                            )),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                result = desk.show(ui, Some(&id), Some(state), true)
                            });
                        },
                    );
                    (frame, result)
                })
            };
            assert!(tap("直播字幕").is_none());
            assert!(tap("隐藏两屏字幕和标题").is_none());
            let command = tap("应用本场字幕").unwrap();
            run.send(Action::LiveCaptions(command)).unwrap();
            let hidden = run.wait(|s| {
                s.live_captions
                    .is_some_and(|v| v.revision == 1 && !v.pending)
            });
            assert_eq!(hidden.live_captions.unwrap().active, command.settings);
            assert!(run.send(Action::LiveCaptions(command)).is_err());
            applied = hidden.live_captions.unwrap().sample_48k;
        } else {
            assert!(s.live_captions.is_none());
            let mut preferences = Settings::launch(Default::default());
            preferences.hide();
            assert!(
                run.send(Action::LiveCaptions(Edit {
                    expected: 0,
                    settings: preferences
                }))
                .is_err()
            );
        }
        run.send(Action::Stop).unwrap();
        run.1.clear();
        let log = orange_sessions::record(&orange_sessions::user_data().unwrap(), 1, &id).unwrap();
        assert_eq!(log.recordings.len(), 1);
        assert!(log.recordings[0].complete);
        assert_eq!(
            log.events
                .iter()
                .filter(|r| r.2 == "caption_layout")
                .count(),
            usize::from(enabled)
        );
    }
    eprintln!(
        "Caption room evidence {}",
        json!({"version":env!("CARGO_PKG_VERSION"),"sample_48k":applied.unwrap(),
        "full_screen":true,"pointer":true,"disabled_denied":true,"stale_denied":true,"two_recordings":true})
    );
}

use super::*;
use crate::{
    room::{Room, RoomStore},
    speech::{Progress, Speech},
};
use std::time::{Duration, Instant};

fn draw(
    ctx: &egui::Context,
    editor: &mut Editor,
    db: &mut RoomStore,
    room: &mut Room,
    digest: &str,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000., 1050.),
            )),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if editor.show(ui, &mut room.rundown, digest, std::iter::empty()) {
                    db.save(room).unwrap();
                }
            });
        },
    )
}
fn click(frame: &mut impl FnMut(Vec<egui::Event>) -> egui::FullOutput, label: &str) {
    frame(vec![]);
    let point = frame(vec![])
        .shapes
        .iter()
        .find_map(|s| {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.job.text == label
            {
                let rect = t.visual_bounding_rect().intersect(s.clip_rect);
                return rect.is_positive().then(|| rect.center());
            }
            None
        })
        .unwrap_or_else(|| panic!("missing visible control {label}"));
    let button = |pressed| egui::Event::PointerButton {
        pos: point,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(vec![egui::Event::PointerMoved(point), button(true)]);
    frame(vec![button(false)]);
}
#[test]
#[ignore = "uses an isolated rehearsal database, actual Mandarin voices and Windows playback"]
fn native_presenter_edits_survive_room_changes_and_speak() {
    assert_eq!(
        std::env::var("ORANGE_TEST_PRESENTER_PROFILE").as_deref(),
        Ok("isolated")
    );
    let mut db = RoomStore::open().unwrap();
    let mut room = db.load().unwrap();
    let duck = orange_avatar::Asset::Builtin {
        id: "orange-duck".into(),
    }
    .content_digest()
    .unwrap()
    .to_owned();
    let fox = orange_avatar::Asset::Builtin {
        id: "studio-fox".into(),
    }
    .content_digest()
    .unwrap()
    .to_owned();
    let voices = orange_voice::installed().unwrap();
    let voice = voices.last().expect("installed Mandarin voice");
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut editor = Editor::default();
    {
        let mut frame = |events| draw(&ctx, &mut editor, &mut db, &mut room, &duck, events);
        click(&mut frame, "当前角色的人设与音色");
        click(&mut frame, "角色的身份、语气和回答风格");
        frame(vec![egui::Event::Text("你是河岸讲解员。".into())]);
        click(&mut frame, "这个角色的经历或专长");
        frame(vec![egui::Event::Text("河岸舞台叫晨光站。".into())]);
        click(&mut frame, "读取本机中文音色");
    }
    let end = Instant::now() + Duration::from_secs(10);
    while editor.voices.is_empty() {
        let _ = draw(&ctx, &mut editor, &mut db, &mut room, &duck, vec![]);
        assert!(Instant::now() < end, "{}", editor.status);
        std::thread::sleep(Duration::from_millis(15));
    }
    {
        let mut frame = |events| draw(&ctx, &mut editor, &mut db, &mut room, &duck, events);
        click(&mut frame, "执行端默认中文音色");
        click(&mut frame, &voice.name);
    }
    assert_eq!(room.rundown.presenters[&duck].voice.id, voice.id);
    db.choose_character(&mut room, "studio-fox").unwrap();
    {
        let mut frame = |events| draw(&ctx, &mut editor, &mut db, &mut room, &fox, events);
        click(&mut frame, "角色的身份、语气和回答风格");
        frame(vec![egui::Event::Text("你是山林向导。".into())]);
    }
    db.choose_character(&mut room, "orange-duck").unwrap();
    drop(db);
    let reopened = RoomStore::open().unwrap().load().unwrap();
    let profile = &reopened.rundown.presenters[&duck];
    assert_eq!(profile.persona, "你是河岸讲解员。");
    assert_eq!(profile.background, "河岸舞台叫晨光站。");
    assert_eq!(reopened.rundown.presenters[&fox].persona, "你是山林向导。");
    let mut missing = profile.voice.clone();
    missing.id = "nonexistent-local-voice".into();
    assert!(orange_voice::programme_pcm_with("你好", &missing, &|| false).is_err());
    let monitor = Speech::with_monitor_muted(true);
    monitor
        .speak_with("欢迎来到河岸舞台，接下来一起出发。", &profile.voice)
        .unwrap();
    let until = Instant::now() + Duration::from_secs(12);
    loop {
        if monitor
            .updates()
            .any(|p| matches!(p,Progress::Playing{mouth,..} if mouth>10))
        {
            break;
        }
        assert!(
            Instant::now() < until,
            "selected voice did not reach the rehearsal audio clock"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    monitor.cancel();
    eprintln!(
        "Reopened two character profiles; selected {} / {}, active monitor interrupted.",
        voice.name, voice.language
    );
}

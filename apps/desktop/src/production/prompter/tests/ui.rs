use super::*;
use crate::production::{
    Panel as Desk,
    tests::{begin, board::verify, destination, finish, listen, movies, path, prepare, stop, wait},
};
use crate::relay::scenes::Editor;
use orange_program::scene::{Deck, ImageStore};
use std::{net::TcpListener, path::Path, process::Command, thread, time::Duration};

struct Window {
    ctx: egui::Context,
    desk: Desk,
    editor: Editor,
    time: f64,
}

impl Window {
    fn new(desk: Desk, editor: Editor) -> Self {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        Self {
            desk,
            editor,
            ctx,
            time: 0.,
        }
    }
    fn draw(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.time += 1. / 60.;
        self.ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1380., 1020.),
                )),
                time: Some(self.time),
                focused: true,
                events,
                ..Default::default()
            },
            |ctx| {
                egui::TopBottomPanel::top("bar").show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| self.desk.toolbar(ui));
                });
                let docked = self.desk.dock(ctx, &mut self.editor, true);
                egui::CentralPanel::default().show(ctx, |ui| {
                    if !docked {
                        self.desk.show(ui, &mut self.editor, true);
                    }
                });
            },
        )
    }
    fn click(&mut self, label: &str) {
        for _ in 0..3 {
            self.draw(vec![]);
        }
        let frame = self.draw(vec![]);
        let point = frame
            .shapes
            .iter()
            .find_map(|item| {
                if let egui::Shape::Text(t) = &item.shape
                    && t.galley.job.text == label
                {
                    let r = t.visual_bounding_rect().intersect(item.clip_rect);
                    if r.is_positive() {
                        return Some(r.center());
                    }
                }
                None
            })
            .unwrap_or_else(|| panic!("missing {label}"));
        for pressed in [true, false] {
            self.draw(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
    }
    fn setup(&mut self) {
        for label in [
            "提词器",
            "填入宠物街示例",
            "进入提词",
            "未关联",
            "#1 · Red",
            "下一段",
            "未关联",
            "#2 · Blue",
            "跟随切场",
        ] {
            self.click(label);
        }
        let p = &self.desk.prompter;
        assert_eq!(p.sections.len(), 3);
        assert_eq!(p.sections[0].scene, Some(1));
        assert_eq!(p.sections[1].scene, Some(2));
        assert!(p.mode == Mode::Scenes);
    }
    fn check(&mut self, section: usize, phrase: &str) {
        let frame = self.draw(vec![]);
        assert_eq!(self.desk.prompter.index, section);
        assert!(frame.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)
            if t.galley.text().contains(phrase) && t.visual_bounding_rect().intersect(s.clip_rect).is_positive())));
    }
}
fn layouts(dir: &Path) -> Editor {
    let mut deck = Deck::default();
    deck.scenes = [(1, "Red", [218, 21, 30]), (2, "Blue", [24, 41, 213])]
        .into_iter()
        .map(|(id, name, bg)| {
            let mut scene = Scene::new(id, name.into());
            scene.background = bg;
            scene
        })
        .collect();
    Editor::with_assets(deck, Ok(ImageStore::new(dir))).independent()
}
#[test]
fn review_keeps_the_previous_draft_until_confirmation_and_supports_plain_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = layouts(dir.path());
    let desk = Desk::new(&mut editor).unwrap();
    let mut w = Window::new(desk, editor);
    w.setup();
    w.click("返回编辑");
    w.click("宠物街四站导览");
    assert!(w.desk.prompter.preview.is_some());
    w.click("确认载入提词稿");
    assert!(w.desk.prompter.preview.is_some());
    assert_eq!(w.desk.prompter.draft, EXAMPLE);
    w.click("取消载入");
    assert_eq!(w.desk.prompter.sections[0].scene, Some(1));
    w.click("宠物街四站导览");
    w.click("仅载入文字");
    assert!(w.desk.prompter.sections.iter().all(|v| v.scene.is_none()));
    w.click("进入提词");
    w.click("第 1 / 4 段");
    w.click("4 · 今天就逛到这个街角。下次想去谁家");
    w.check(3, "今天就逛到这个街角");
    assert!(!w.desk.prompter.scroll.playing());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn four_station_guide_loads_by_decision_and_stays_out_of_the_room() {
    let tmp = tempfile::tempdir().unwrap();
    let (_, deck) = crate::scene_studio::transfer::tests::install_pet_street(tmp.path());
    let original = deck.clone();
    let mut editor = Editor::with_assets(deck, Ok(ImageStore::new(tmp.path()))).independent();
    let desk = Desk::new(&mut editor).unwrap();
    let mut w = Window::new(desk, editor);
    for label in ["提词器", "宠物街四站导览"] {
        w.click(label);
    }
    assert!(w.desk.prompter.draft.is_empty());
    w.click("确认载入提词稿");
    assert!(w.desk.prompter.preview.is_none());
    assert_eq!(
        w.desk
            .prompter
            .sections
            .iter()
            .map(|v| v.scene)
            .collect::<Vec<_>>(),
        [Some(1), Some(2), Some(3), Some(4)]
    );
    assert_eq!(
        (w.desk.prompter.scroll.size, w.desk.prompter.scroll.rate),
        (34, 18)
    );
    assert_eq!(w.editor.saved_layouts(), original.scenes);
    assert!(!w.desk.busy());
    w.click("进入提词");
    w.check(0, "花店刚开门");
}

#[test]
fn prompting_is_local_and_keeps_the_launch_request_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let mut editor = layouts(tmp.path());
    let mut desk = Desk::new(&mut editor).unwrap();
    desk.recording = Some(crate::production::default_recording(tmp.path().into()));
    let session = crate::production::nonce().unwrap();
    let before = desk.config(&editor, &session).unwrap();
    let mut w = Window::new(desk, editor);
    w.setup();
    assert!(w.desk.active.is_none() && !w.desk.open);
    w.click("单段");
    w.click("上一段");
    w.check(0, "欢迎来到宠物街");
    w.click("开始滚动");
    assert!(w.desk.prompter.scroll.playing());
    w.click("暂停滚动");
    assert!(!w.desk.prompter.scroll.playing());
    w.click("连续读稿");
    w.click("回到段首");
    w.click("开始滚动");
    for _ in 0..32 {
        w.time += 0.46;
        w.draw(vec![]);
        if w.desk.prompter.index > 0 {
            break;
        }
    }
    w.check(1, "它刚睡醒");
    w.click("提词器");
    assert!(!w.desk.prompter.visible && !w.desk.prompter.scroll.playing());
    assert_eq!(before, w.desk.config(&w.editor, &session).unwrap());
    w.desk.bind_room(2, tmp.path());
    assert!(w.desk.prompter.draft.is_empty() && w.desk.prompter.sections.is_empty());
}

fn inspect(file: &Path, origin: u64, cut: u64) -> Value {
    let mut evidence = verify(file, origin, cut, None);
    let decode = |args: &[&str]| {
        let result = Command::new(
            path("FFMPEG_BIN").join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)),
        )
        .args(["-nostdin", "-xerror", "-v", "error", "-i"])
        .arg(file)
        .args(args)
        .arg("-")
        .output()
        .unwrap();
        assert!(result.status.success());
        result.stdout
    };
    let raw = decode(&[
        "-an",
        "-vf",
        "scale=64:36:flags=area",
        "-fps_mode",
        "passthrough",
        "-pix_fmt",
        "rgb24",
        "-f",
        "rawvideo",
    ]);
    assert_eq!(
        raw.len() as u64,
        64 * 36 * 3 * (evidence["before"].as_u64().unwrap() + evidence["after"].as_u64().unwrap())
    );
    let mut worst = 0;
    for frame in raw.as_chunks::<{ 64 * 36 * 3 }>().0 {
        for pixel in frame.as_chunks::<3>().0 {
            for c in 0..3 {
                worst = worst.max(pixel[c].abs_diff(frame[c]));
            }
        }
    }
    assert!(worst < 16, "unexpected overlay: {worst}");
    let audio = decode(&["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    assert!(audio.len() > 96000);
    let peak = audio
        .as_chunks::<2>()
        .0
        .iter()
        .map(|v| i16::from_le_bytes(*v).unsigned_abs())
        .max()
        .unwrap();
    assert!(peak <= 8);
    evidence["peak_pcm"] = peak.into();
    evidence["max_channel_spread"] = worst.into();
    evidence
}

#[test]
#[ignore = "packaged local studio, synthetic scenes, two FFmpeg receivers"]
fn prompter_tracks_only_live_takes_and_never_enters_the_programme() {
    let (dir, _, mut desk) = prepare("studio-prompt");
    let editor = layouts(&dir);
    let sockets = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [a, b] = sockets
        .each_ref()
        .map(|p| p.local_addr().unwrap().to_string());
    drop(sockets);
    desk.destinations = vec![
        destination(&a, orange_program::canvas::Canvas::Landscape),
        destination(&b, orange_program::canvas::Canvas::Portrait),
    ];
    let mut wide = listen(&dir, &a, "wide");
    let mut tall = listen(&dir, &b, "tall");
    let mut w = Window::new(desk, editor);
    w.setup();
    w.click("返回编辑");
    let file = dir.join("本地提词.orange-prompt");
    let saved = file::encode(&w.desk.prompter, w.editor.saved_layouts(), false).unwrap();
    file::save(&file, &saved, false).unwrap();
    w.click("清空稿件…");
    w.click("确认清空稿件");
    assert!(w.desk.prompter.draft.is_empty());
    let blob = file::Import::read(&file).unwrap();
    w.desk.prompter.preview = Some(exchange::Preview::new(blob, w.editor.saved_layouts()));
    w.click("确认载入提词稿");
    assert!(w.desk.prompter.mode == Mode::Single && !w.desk.prompter.reading);
    assert_eq!(w.desk.prompter.sections[1].scene, Some(2));
    w.click("进入提词");
    w.click("跟随切场");
    w.desk.open = true;
    begin(&mut w.desk, &w.editor);
    let initial = wait(w.desk.active.as_ref().unwrap(), |s| {
        s["recording"]["duration_ms"].as_u64().unwrap_or(0) > 1600
            && s["destinations"]
                .as_array()
                .is_some_and(|ds| ds.len() == 2 && ds.iter().all(|d| d["state"] == "sending"))
    });
    let id = initial["session_id"].as_str().unwrap();
    w.check(0, "欢迎来到宠物街");
    w.click("开始滚动");
    let next = w.editor.saved_scenes()[1].clone();
    w.editor.preview_saved(&next).unwrap();
    let _ = egui::Context::default().run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| w.editor.edit(ui, |_| Ok(())));
    });
    assert_eq!(w.editor.ready().unwrap().id, 2);
    w.check(0, "欢迎来到宠物街");
    w.draw(vec![egui::Event::Key {
        key: egui::Key::F9,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    let changed = wait(w.desk.active.as_ref().unwrap(), |s| {
        s["scene"]["id"] == 2 && s["scene"]["pending"] == false
    });
    let cut = changed["scene"]["sample_48k"].as_u64().unwrap();
    w.check(1, "它刚睡醒");
    w.click("录制与推流");
    assert!(!w.desk.open);
    w.check(1, "它刚睡醒");
    thread::sleep(Duration::from_millis(1300));
    let after = w.desk.active.as_ref().unwrap().state().snapshot;
    assert_eq!(after["scene"]["version"], 1);
    assert_eq!(after["recording"]["run"], initial["recording"]["run"]);
    for i in 0..2 {
        assert_eq!(
            after["destinations"][i]["connection"],
            initial["destinations"][i]["connection"]
        );
    }
    stop(&mut w.desk);
    finish(&mut wide);
    finish(&mut tall);
    let journal = path("ORANGE_OUTPUT_TEST_HOME").join(if cfg!(windows) {
        "Orange Streaming/SceneStudio"
    } else {
        "Library/Application Support/Orange Streaming/SceneStudio"
    });
    let mut diag = vec![];
    orange_sessions::export(&journal, 1, id, &mut diag).unwrap();
    let diag = String::from_utf8(diag).unwrap();
    for phrase in ["宠物街", "橘猫", "它刚睡醒", "玩具", "飞盘"] {
        for text in [&diag, &initial.to_string(), &changed.to_string()] {
            assert!(!text.contains(phrase));
        }
    }
    let files = movies(&dir);
    assert_eq!(files.len(), 1);
    let origin = |i: usize| {
        initial["destinations"][i]["source_origin_ms"]
            .as_u64()
            .unwrap()
    };
    eprintln!(
        "Prompter evidence {}",
        serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"cut_48k":cut,"preview_held":true,"connections_kept":true,"diagnostics_clean":true,"file_round_trip":true,
        "wide":inspect(&dir.join("wide.flv"),origin(0),cut),"tall":inspect(&dir.join("tall.flv"),origin(1),cut),"recording":inspect(&files[0],0,cut)})
    );
}

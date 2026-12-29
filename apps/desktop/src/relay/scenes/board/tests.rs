use super::*;
use orange_program::scene::{
    capture::{Kind, Target},
    media::{Clip, Format, MediaFile},
};
use std::time::{Duration, Instant};

fn scenes() -> Deck {
    let mut deck = Deck::default();
    for _ in 2..8 {
        deck.create(false).unwrap();
    }
    deck.selected = 1;
    for s in &mut deck.scenes {
        s.name = format!("Studio {}", s.id);
    }
    deck.validate().unwrap();
    deck
}

fn wait_for(board: &mut Board, ctx: &egui::Context, items: &[&Scene]) {
    let end = Instant::now() + Duration::from_secs(7);
    loop {
        board.sync(ctx, items, Err("no library"));
        if board.job.is_none() && board.tiles.len() == items.len() {
            return;
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_sheet_removes_devices_clips_voice_and_asset_identity_before_rendering() {
    let mut s = Scene::new(17, "Sample".into());
    s.add(Input::Capture {
        source: Kind::Window,
        standby_on_loss: true,
        stretch: false,
        target: Some(Target::Window {
            handle: 10,
            process: 20,
            thread: 30,
            class: "private-input".into(),
        }),
    })
    .unwrap();
    s.layers[0].portrait.visible = false;
    s.layers[0].video_delay_ms = 350;
    for format in [Format::Wav, Format::Mp4] {
        s.add(Input::Media {
            clip: Clip::new(MediaFile {
                format,
                digest: "aa".repeat(32),
            }),
        })
        .unwrap();
    }
    s.layers[2].landscape.visible = false;
    s.add(Input::Avatar {
        digest: "bb".repeat(32),
    })
    .unwrap();
    s.layers[3].portrait.visible = false;
    s.layers[3].landscape.visible = false;
    assert!(matches_search(&s, "sample", Filter::Capture));
    assert!(matches_search(&s, "#17", Filter::Host));
    assert!(matches_search(&s, "", Filter::Media));
    assert!(!matches_search(&s, "#1", Filter::All));
    let mut layout = s.clone();
    Layout::default().prepare(&mut layout, false);
    assert!(layout.bindings().is_empty() && layout.clips().next().is_none() && !layout.tone);
    assert!(
        layout
            .layers
            .iter()
            .all(|l| matches!(l.input, Input::Solid { .. }))
    );
    let [wide, tall] = render(&layout, &Err("no files")).unwrap();
    assert_eq!((wide.size, tall.size), ([320, 180], [180, 320]));
    assert_eq!(wide.pixels[0], egui::Color32::from_rgb(40, 91, 150));
    assert_eq!(tall.pixels[0], egui::Color32::from_rgb(21, 122, 111));
    assert_eq!(s.bindings().len(), 1);
    assert_eq!(s.clips().count(), 2);
}

#[test]
fn page_replacement_discards_late_results_and_isolates_failed_images() {
    let mut deck = scenes();
    let ctx = egui::Context::default();
    let mut board = Board::default();
    let first = deck.scenes.iter().take(PAGE).collect::<Vec<_>>();
    wait_for(&mut board, &ctx, &first);
    assert!(
        board
            .tiles
            .iter()
            .all(|tile| matches!(tile.images, Some(Ok(_))))
    );
    let generation = board.generation;
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    board.job = Some(Job {
        rx,
        stop: stop.clone(),
    });
    deck.scenes[6]
        .add(Input::Image {
            digest: "aa".repeat(32),
            stretch: false,
        })
        .unwrap();
    let last = deck.scenes[6..].iter().collect::<Vec<_>>();
    board.sync(&ctx, &last, Err("no library"));
    assert!(stop.load(Ordering::Acquire) && board.tiles.is_empty());
    tx.send((5, Err("late"))).unwrap();
    drop(tx);
    wait_for(&mut board, &ctx, &last);
    assert!(board.generation > generation);
    assert!(matches!(board.tiles[0].images, Some(Err("no library"))));
    assert!(matches!(board.tiles[1].images, Some(Ok(_))));
    let generation = board.generation;
    deck.scenes[6].layers.clear();
    wait_for(
        &mut board,
        &ctx,
        &deck.scenes[6..].iter().collect::<Vec<_>>(),
    );
    assert!(board.generation > generation && matches!(board.tiles[0].images, Some(Ok(_))));
    board.close();
    assert!(board.tiles.is_empty());
}

fn key(key: egui::Key, repeat: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat,
        modifiers: egui::Modifiers::COMMAND,
    }
}

fn draw(
    editor: &mut super::super::Editor,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1350., 970.),
            )),
            focused: true,
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| editor.edit(ui, |_| Ok(())));
        },
    )
}

pub(crate) fn press(editor: &mut super::super::Editor, ctx: &egui::Context, label: &str) {
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut last = None;
    let pos = loop {
        let out = draw(editor, ctx, vec![]);
        let pos = out.shapes.iter().find_map(|s| {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.job.text == label
            {
                let rect = t.visual_bounding_rect().intersect(s.clip_rect);
                if rect.is_positive() {
                    return Some(rect.center());
                }
            }
            None
        });
        if let Some(pt) = pos
            && last == pos
            && editor.board.job.is_none()
        {
            break pt;
        }
        assert!(Instant::now() < deadline, "missing {label}");
        last = pos;
        std::thread::sleep(Duration::from_millis(12));
    };
    let button = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    draw(
        editor,
        ctx,
        vec![egui::Event::PointerMoved(pos), button(true)],
    );
    draw(editor, ctx, vec![button(false)]);
}

#[test]
fn browse_by_page_and_choose_a_preview_without_reordering_saved_scenes() {
    let ctx = egui::Context::default();
    ctx.style_mut(|v| v.animation_time = 0.);
    let deck = scenes();
    let mut editor = super::super::Editor::with_assets(deck.clone(), Err("unused"));
    press(&mut editor, &ctx, "场景速览…");
    press(&mut editor, &ctx, "下一页");
    assert_eq!(editor.saved, deck);
    assert_eq!(editor.board.page, 1);
    let id = deck.scenes[7].id;
    press(&mut editor, &ctx, &format!("选为预览 #{id}"));
    assert_eq!(editor.saved.selected, id);
    assert_eq!(editor.saved.scenes, deck.scenes);
    assert!(!editor.board.open && !editor.pending());
    press(&mut editor, &ctx, "场景速览…");
    assert_eq!(editor.board.page, 1);
    press(&mut editor, &ctx, "上一页");
    press(&mut editor, &ctx, "定位当前预览");
    assert_eq!(editor.board.page, 1);
}

#[test]
fn typing_a_scene_number_never_triggers_a_preview_shortcut() {
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let original = scenes();
    let mut editor = super::super::Editor::with_assets(original.clone(), Err("unused"));
    press(&mut editor, &ctx, "场景速览…");
    press(&mut editor, &ctx, "场景名或 #编号");
    draw(&mut editor, &ctx, vec![key(egui::Key::Num2, false)]);
    assert_eq!(editor.saved, original);
    draw(&mut editor, &ctx, vec![egui::Event::Text("#7".into())]);
    let stop = Instant::now() + Duration::from_secs(5);
    loop {
        draw(&mut editor, &ctx, vec![]);
        if editor.board.tiles.len() == 1 && editor.board.job.is_none() {
            break;
        }
        assert!(Instant::now() < stop, "query {}", editor.board.search);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(editor.board.tiles[0].scene.id, 7);
    assert_eq!(editor.saved, original);
    press(&mut editor, &ctx, "选为预览 #7");
    assert_eq!(editor.saved.selected, 7);
}

#[test]
fn shortcut_requires_one_fresh_press_with_the_board_in_front() {
    let ctx = egui::Context::default();
    ctx.style_mut(|v| v.animation_time = 0.);
    let deck = scenes();
    let mut editor = super::super::Editor::with_assets(deck.clone(), Err("unused"));
    // egui derives repeats from the set of keys already down.
    draw(&mut editor, &ctx, vec![key(egui::Key::Num2, false)]);
    press(&mut editor, &ctx, "场景速览…");
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        draw(&mut editor, &ctx, vec![]);
        if editor.board.job.is_none() && editor.board.tiles.len() == PAGE {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(8));
    }
    use egui::Key::*;
    for events in [
        vec![key(Num2, true)],
        vec![key(Num3, false), key(Num4, false)],
        vec![key(Num5, false), key(F9, false)],
    ] {
        draw(&mut editor, &ctx, events);
        assert_eq!(editor.saved.selected, 1);
    }
    draw(&mut editor, &ctx, vec![key(Num6, false)]);
    assert_eq!(editor.saved.selected, deck.scenes[5].id);
    assert!(!editor.board.open);
}

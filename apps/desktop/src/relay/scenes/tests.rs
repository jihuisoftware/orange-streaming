use super::*;
use egui::{Event, Pos2};

struct Ui {
    ctx: egui::Context,
    store: RoomStore,
    room: Room,
    editor: Editor,
}
fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }
}
impl Ui {
    fn settle_media(&mut self) {
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            self.draw(vec![]);
            if !self.editor.media.busy() {
                break;
            }
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    fn new() -> Self {
        let store = RoomStore::initialize(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        let room = store.load().unwrap();
        let editor = Editor::new(store.scenes().unwrap());
        Self {
            ctx: Default::default(),
            store,
            room,
            editor,
        }
    }
    fn draw(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(850., 1100.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.group(|ui| self.editor.show(ui, &mut self.store, &mut self.room));
                });
            },
        )
    }
    fn click(&mut self, label: &str) {
        self.draw(vec![]);
        let p = self
            .draw(vec![])
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.job.text == label
                {
                    let r = t.visual_bounding_rect().intersect(s.clip_rect);
                    return r.is_positive().then(|| r.center());
                }
                None
            })
            .unwrap_or_else(|| panic!("control not found: {label}"));
        self.draw(vec![Event::PointerMoved(p), button(p, true)]);
        self.draw(vec![button(p, false)]);
    }
    fn drag_inset(&mut self) {
        let frame = self.draw(vec![]);
        let id = self.editor.preview.as_ref().unwrap().texture.id();
        let bounds = self
            .ctx
            .tessellate(frame.shapes, frame.pixels_per_point)
            .into_iter()
            .find_map(|shape| {
                if let egui::epaint::Primitive::Mesh(m) = shape.primitive
                    && m.texture_id == id
                {
                    Some(m.calc_bounds())
                } else {
                    None
                }
            })
            .unwrap();
        let point =
            |x: f32, y: f32| bounds.min + egui::vec2(bounds.width() * x, bounds.height() * y);
        let from = point(0.75, 0.75);
        let to = point(0.35, 0.35);
        self.draw(vec![Event::PointerMoved(from), button(from, true)]);
        self.draw(vec![Event::PointerMoved(point(0.70, 0.70))]);
        self.draw(vec![Event::PointerMoved(to)]);
        self.draw(vec![button(to, false)]);
    }
}

#[test]
fn room_scene_overview_preserves_versions_until_the_operator_selects_a_layout() {
    let mut ui = Ui::new();
    ui.ctx.style_mut(|s| s.animation_time = 0.);
    let deck = ui.store.scenes().unwrap();
    let version = ui.room.revision;
    ui.click("场景速览…");
    ui.click("含形象");
    let frame = ui.draw(vec![]);
    assert!(frame.shapes.iter().any(|item|matches!(&item.shape,egui::Shape::Text(t) if t.galley.job.text.contains("没有匹配的场景"))));
    ui.click("定位当前预览");
    let deadline = Instant::now() + Duration::from_secs(7);
    while !ui.editor.board.loaded(2) {
        ui.draw(vec![]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(8));
    }
    assert_eq!(ui.room.revision, version);
    assert_eq!(ui.store.scenes().unwrap(), deck);
    ui.click("选为预览 #2");
    assert_eq!(ui.room.revision, version + 1);
    let updated = ui.store.scenes().unwrap();
    assert_eq!(updated.selected, 2);
    assert_eq!(updated.scenes, deck.scenes);
    ui.click("撤销");
    assert_eq!(ui.store.scenes().unwrap(), deck);
    ui.click("重做");
    assert_eq!(ui.store.scenes().unwrap(), updated);
}

#[test]
fn legacy_room_stages_multiple_layers_then_commits_one_revision() {
    let mut ui = Ui::new();
    let mut deck = Deck::default();
    let mut s = Scene::new(2, "Panels".into());
    for (x, y) in [(100, 110), (350, 270), (700, 540)] {
        s.add(Input::Solid {
            rgb: [35, 139, 195],
        })
        .unwrap();
        s.layers.last_mut().unwrap().landscape.bounds = Rect {
            x,
            y,
            w: 100,
            h: 150,
        };
    }
    deck.scenes[1] = s;
    deck.selected = 2;
    ui.store.save_scenes(&mut ui.room, &deck).unwrap();
    ui.editor = Editor::new(ui.store.scenes().unwrap());
    let version = ui.room.revision;
    ui.click("多选排版");
    ui.click("全选可排版图层");
    ui.click("靠下");
    ui.click("水平等距");
    assert!(ui.editor.pending() && ui.editor.ready().is_none());
    assert_eq!(ui.store.scenes().unwrap(), deck);
    assert_eq!(ui.room.revision, version);
    ui.click("应用排版");
    assert_eq!(ui.room.revision, version + 1);
    let saved = ui.store.scenes().unwrap();
    let got = saved
        .current()
        .layers
        .iter()
        .map(|l| (l.landscape.bounds.x, l.landscape.bounds.y))
        .collect::<Vec<_>>();
    assert_eq!(got, [(100, 540), (400, 540), (700, 540)]);
    ui.click("撤销");
    assert_eq!(ui.store.scenes().unwrap(), deck);
    ui.click("重做");
    assert_eq!(ui.store.scenes().unwrap(), saved);
}

#[test]
fn layer_reuse_legacy_room_saves_with_one_revision() {
    let mut ui = Ui::new();
    ui.click("画中画");
    let version = ui.room.revision;
    let deck = ui.store.scenes().unwrap();
    ui.click("复用图层");
    assert_eq!(ui.store.scenes().unwrap(), deck);
    ui.click("加入当前草稿");
    let after = ui.store.scenes().unwrap();
    assert_eq!(ui.room.revision, version + 1);
    assert_eq!(after.current().layers.len(), 2);
    assert_eq!(
        after.current().layers[1].landscape,
        after.current().layers[0].landscape
    );
    ui.click("撤销");
    assert_eq!(ui.store.scenes().unwrap(), deck);
    ui.click("重做");
    assert_eq!(ui.store.scenes().unwrap(), after);
}

#[test]
fn presenter_selection_is_versioned_and_never_replaced_implicitly() {
    let mut ui = Ui::new();
    let actor = |id: &str| orange_avatar::Asset::Builtin { id: id.into() };
    let duck = actor("orange-duck");
    let fox = actor("copper-fox");
    ui.editor.select_actor(&duck, "鸭子");
    ui.click("+ 虚拟形象");
    ui.click("+ 虚拟形象");
    assert!(ui.editor.uses_actor(&duck));
    let saved = ui.store.scenes().unwrap();
    let layers = saved.current().layers.len();
    assert_eq!(saved.current().host(), duck.content_digest().ok());
    assert_eq!(
        saved
            .current()
            .layers
            .iter()
            .filter(|l| matches!(l.input, Input::Avatar { .. }))
            .count(),
        1
    );
    ui.editor.select_actor(&fox, "狐狸");
    ui.draw(vec![]);
    assert!(ui.editor.ready().is_none());
    assert_eq!(
        ui.store.scenes().unwrap().current().host(),
        duck.content_digest().ok()
    );
    ui.click("改用房间角色 · 狐狸");
    ui.editor.stop_preview();
    let saved = ui.store.scenes().unwrap();
    assert_eq!(saved.current().layers.len(), layers);
    assert_eq!(saved.current().host(), fox.content_digest().ok());
    assert!(!ui.editor.uses_actor(&duck) && ui.editor.uses_actor(&fox));
}

#[test]
fn music_import_preview_controls_and_saved_settings_use_no_output_device() {
    let tmp = tempfile::tempdir().unwrap();
    let store = orange_program::scene::ImageStore::new(tmp.path());
    let source = tmp.path().join("调音测试.wav");
    let bytes = 48000u32 * 2 * 4;
    let mut wav = b"RIFF".to_vec();
    wav.extend_from_slice(&(bytes + 36).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend_from_slice(&48000u32.to_le_bytes());
    wav.extend_from_slice(&96000u32.to_le_bytes());
    wav.extend_from_slice(b"\x02\0\x10\0data");
    wav.extend_from_slice(&bytes.to_le_bytes());
    wav.resize(bytes as usize + 44, 0);
    std::fs::write(&source, wav).unwrap();
    let mut ui = Ui::new();
    ui.editor.media.use_store(store.clone());
    ui.editor
        .media
        .import_with(&ui.ctx, 1, None, move || Some(source));
    ui.settle_media();
    let deadline = Instant::now() + Duration::from_secs(8);
    while ui.editor.ready().is_none() {
        ui.draw(vec![]);
        assert!(Instant::now() < deadline, "{}", ui.editor.error);
        std::thread::sleep(Duration::from_millis(20));
    }
    ui.click("暂停");
    ui.click("继续");
    ui.click("循环");
    ui.click("素材静音");
    ui.click("送入录像");
    ui.click("从头播放");
    let persisted = ui.store.scenes().unwrap();
    let clip = persisted.current().clips().next().unwrap().1;
    assert!(clip.repeat && clip.audio.muted);
    assert!(clip.sends.stream && !clip.sends.recording && clip.sends.monitor);
    assert!(store.media_path(&clip.file).unwrap().exists());
    ui.editor.stop_preview();
    ui.editor = Editor::new(persisted);
    assert!(ui.editor.ready().is_none());
}

#[test]
fn applying_paused_in_and_out_points_keeps_the_original_and_supports_undo() {
    trim_paused_positions(false);
}

#[test]
fn applying_a_trial_restarts_the_saved_excerpt_without_changing_repeat() {
    trim_paused_positions(true);
}

fn trim_paused_positions(trial: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let library = orange_program::scene::ImageStore::new(tmp.path());
    let source = library
        .import_scene_from(
            &include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/templates/OrangeLive.orange-scene"
            ))[..],
        )
        .unwrap();
    let original = source.clips().next().unwrap().1.file.clone();
    let path = library.media_path(&original).unwrap();
    let mut ui = Ui::new();
    ui.editor.media.use_store(library.clone());
    ui.editor
        .media
        .import_with(&ui.ctx, 1, None, move || Some(path));
    ui.settle_media();
    let id = ui
        .store
        .scenes()
        .unwrap()
        .current()
        .clips()
        .next()
        .unwrap()
        .0;
    let pause_at = |ui: &mut Ui, ms: u64| {
        let until = Instant::now() + Duration::from_secs(7);
        while ui.editor.media.displayed_sample(id).unwrap_or(0) < ms * 48 {
            ui.draw(vec![]);
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(15));
        }
        ui.click("暂停");
        ui.draw(vec![]);
        ui.editor.media.displayed_sample(id).unwrap() / 48
    };
    let first = pause_at(&mut ui, 160);
    ui.click("编辑播放区间…");
    ui.click("用暂停位置设入点");
    assert!(
        ui.store
            .scenes()
            .unwrap()
            .current()
            .clips()
            .next()
            .unwrap()
            .1
            .trim
            .full()
    );
    ui.click("继续");
    let last = pause_at(&mut ui, first + 320);
    ui.click("用暂停位置设出点");
    let original_loop = ui
        .store
        .scenes()
        .unwrap()
        .current()
        .clips()
        .next()
        .unwrap()
        .1
        .repeat;
    if trial {
        ui.click("循环试播选段");
        assert!(ui.editor.ready().is_none());
        let deadline = Instant::now() + Duration::from_secs(7);
        loop {
            ui.draw(vec![]);
            if ui
                .editor
                .media
                .displayed_sample(id)
                .is_some_and(|n| (first * 48..last * 48).contains(&n))
            {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        ui.click("暂停");
        ui.draw(vec![]);
        assert!(
            ui.store
                .scenes()
                .unwrap()
                .current()
                .clips()
                .next()
                .unwrap()
                .1
                .trim
                .full()
        );
        assert!(ui.editor.ready().is_none());
    }
    ui.click("应用播放区间");
    let saved = ui.store.scenes().unwrap();
    let clip = saved.current().clips().next().unwrap().1;
    assert_eq!(u64::from(clip.trim.start_ms), first);
    assert_eq!(clip.trim.end_ms.map(u64::from), Some(last));
    assert_eq!(clip.repeat, original_loop);
    assert_eq!(clip.file, original);
    let until = Instant::now() + Duration::from_secs(5);
    while ui.editor.media.displayed_sample(id).is_none() {
        ui.draw(vec![]);
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(10));
    }
    let n = ui.editor.media.displayed_sample(id).unwrap();
    assert!((first * 48..last * 48).contains(&n));
    ui.click("恢复完整素材");
    assert!(
        ui.store
            .scenes()
            .unwrap()
            .current()
            .clips()
            .next()
            .unwrap()
            .1
            .trim
            .full()
    );
    ui.click("撤销");
    assert_eq!(ui.store.scenes().unwrap(), saved);
    ui.editor.stop_preview();
    assert!(library.open_clip(&original).is_ok());
}
#[test]
fn subtitle_import_is_persisted_and_layout_changes_can_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let store = orange_program::scene::ImageStore::new(dir.path());
    let demo = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/templates/OrangeLive.orange-scene"
    ));
    let source = store.import_scene_from(&demo[..]).unwrap();
    let file = store
        .media_path(&source.clips().next().unwrap().1.file)
        .unwrap();
    let mut ui = Ui::new();
    ui.editor.media.use_store(store.clone());
    ui.editor
        .media
        .import_with(&ui.ctx, 1, None, move || Some(file));
    ui.settle_media();
    let deck = ui.store.scenes().unwrap();
    let (id, clip) = deck.current().clips().next().unwrap();
    let srt = dir.path().join("speech.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:03,000\nOrange").unwrap();
    ui.editor
        .media
        .subtitles_with(&ui.ctx, 1, id, clip, move || Some(srt));
    ui.settle_media();
    let until = Instant::now() + Duration::from_secs(5);
    while ui.editor.media.displayed_sample(id).unwrap_or(0) < 9600 {
        ui.draw(vec![]);
        assert!(Instant::now() < until, "no local video playhead");
        std::thread::sleep(Duration::from_millis(15));
    }
    ui.click("暂停");
    ui.click("核对字幕与时间");
    for _ in 0..16 {
        ui.draw(vec![]);
    }
    let paused = ui.editor.media.displayed_sample(id).unwrap();
    ui.click("将本条开始对齐到暂停画面");
    ui.click("核对字幕与时间");
    ui.click("竖屏 9:16");
    ui.click("当前画幅显示字幕");
    let saved = ui.store.scenes().unwrap();
    let track = saved
        .current()
        .clips()
        .next()
        .unwrap()
        .1
        .subtitles
        .as_ref()
        .unwrap();
    assert_eq!(track.shift_ms, (paused / 48) as i32);
    assert!(track.shift_ms > 0 && track.landscape.visible && !track.portrait.visible);
    ui.click("移除字幕");
    assert!(
        ui.store
            .scenes()
            .unwrap()
            .current()
            .clips()
            .next()
            .unwrap()
            .1
            .subtitles
            .is_none()
    );
    ui.click("撤销");
    ui.settle_media();
    assert_eq!(saved, ui.store.scenes().unwrap());
    ui.editor.stop_preview();
}
#[test]
fn selecting_a_logical_capture_layer_requires_explicit_binding() {
    let mut ui = Ui::new();
    ui.click("+ 窗口");
    ui.click("来源中断时整场切备用并静音");
    ui.click("200 ms");
    assert_eq!(
        ui.store.scenes().unwrap().current().layers[1].video_delay_ms,
        200
    );
    assert!(ui.editor.ready().is_none());
    let deck = ui.store.scenes().unwrap();
    assert!(deck.current().bindings().is_empty());
    assert!(matches!(
        deck.current().layers[1].input,
        Input::Capture {
            source: Kind::Window,
            standby_on_loss: true,
            target: None,
            ..
        }
    ));
    ui.click("显示");
    assert!(ui.editor.ready().is_none());
    ui.click(Canvas::Portrait.label());
    ui.click("显示");
    assert!(ui.editor.ready().is_some());
    ui.click("+ 显示器");
    assert!(ui.editor.ready().is_none());
    assert!(ui.editor.capture.frames.frames.is_empty());
    assert!(ui.store.scenes().unwrap().current().bindings().is_empty());
    ui.click("撤销");
    assert!(ui.editor.ready().is_some());
    ui.click("+ 摄像头");
    assert!(ui.editor.ready().is_none());
    assert!(ui.editor.capture.frames.frames.is_empty());
    assert!(matches!(
        ui.editor.deck.current().layers.last().unwrap().input,
        Input::Capture {
            source: Kind::Camera,
            target: None,
            ..
        }
    ));
}

#[test]
fn layout_review_blocks_a_take_and_adding_a_set_is_undoable() {
    let mut ui = Ui::new();
    ui.ctx.style_mut(|v| v.animation_time = 0.);
    let before = ui.store.scenes().unwrap();
    ui.click("纯布局…");
    ui.click("试用三场布局");
    assert!(ui.editor.pending() && ui.editor.ready().is_none());
    ui.click("取消套用");
    assert_eq!(ui.store.scenes().unwrap(), before);
    ui.click("套用当前布局…");
    ui.click("确认追加所选场景");
    ui.settle_media();
    let added = ui.store.scenes().unwrap();
    assert_eq!(added.scenes.len(), 3);
    assert!(!added.current().tone);
    assert_eq!(added.current().layers, before.current().layers);
    ui.click("撤销");
    assert_eq!(ui.store.scenes().unwrap(), before);
    ui.click("重做");
    assert_eq!(ui.store.scenes().unwrap(), added);

    // Omit all replaceable content. Skipping the video also drops its
    // subtitle prompt. The three independent scenes are one history step.
    ui.click("试用三场布局");
    for _ in 0..5 {
        ui.click("跳过此项");
    }
    ui.click("确认追加所选场景");
    for _ in 0..4 {
        ui.draw(vec![]);
    }
    let group = ui.store.scenes().unwrap();
    assert_eq!(group.scenes.len(), 6);
    assert_eq!(group.current().countdowns().next().unwrap().1, 60);
    ui.click("撤销");
    assert_eq!(ui.store.scenes().unwrap(), added);
}

#[test]
fn canvas_crop_is_a_single_legacy_room_edit_and_keeps_the_mask_and_asset() {
    let mut ui = Ui::new();
    ui.ctx.style_mut(|s| s.animation_time = 0.);
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("sample.png");
    image::RgbaImage::from_pixel(640, 360, image::Rgba([20, 120, 200, 255]))
        .save(&file)
        .unwrap();
    let bytes = std::fs::read(&file).unwrap();
    let store = orange_program::scene::ImageStore::new(tmp.path());
    ui.editor.media.use_store(store.clone());
    let src = file.clone();
    ui.editor
        .media
        .import_with(&ui.ctx, 1, None, move || Some(src));
    ui.settle_media();
    ui.click("局部遮挡");
    ui.click("遮挡上沿");
    ui.click("锁定");
    ui.click("画布裁剪");
    assert!(!ui.editor.crop.active());
    ui.click("锁定");
    let before = ui.store.scenes().unwrap();
    let version = ui.room.revision;
    ui.click("画布裁剪");
    assert!(ui.editor.pending());
    ui.click("1:1");
    ui.click("预览裁剪");
    assert_eq!(ui.store.scenes().unwrap(), before);
    assert_eq!(ui.room.revision, version);
    ui.click("应用裁剪");
    ui.settle_media();
    let saved = ui.store.scenes().unwrap();
    let mut expected = before.clone();
    let index = expected.selected_index();
    let layer = expected.scenes[index].layers.last_mut().unwrap();
    assert_eq!(layer.masks.len(), 1);
    layer.landscape.crop = Rect {
        x: 218,
        y: 0,
        w: 563,
        h: 1000,
    };
    assert_eq!(saved, expected);
    assert_eq!(ui.room.revision, version + 1);
    ui.click("撤销");
    assert_eq!(ui.store.scenes().unwrap(), before);
    ui.click("重做");
    assert_eq!(ui.store.scenes().unwrap(), saved);
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
}

#[test]
fn canvas_blackout_is_one_edit_and_does_not_move_or_rewrite_the_source() {
    let mut ui = Ui::new();
    ui.ctx.style_mut(|s| s.animation_time = 0.);
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("private-screen.png");
    image::RgbaImage::from_pixel(320, 180, image::Rgba([201, 110, 81, 255]))
        .save(&file)
        .unwrap();
    let bytes = std::fs::read(&file).unwrap();
    let store = orange_program::scene::ImageStore::new(tmp.path());
    ui.editor.media.use_store(store.clone());
    let source = file.clone();
    ui.editor
        .media
        .import_with(&ui.ctx, 1, None, move || Some(source));
    ui.settle_media();
    let before = ui.store.scenes().unwrap();
    ui.click("局部遮挡");
    ui.click("在画布框选");
    assert!(ui.editor.masks.active() && ui.editor.ready().is_none());
    ui.click("取消框选");
    assert!(!ui.editor.masks.active());
    assert_eq!(ui.store.scenes().unwrap(), before);
    ui.click("在画布框选");
    ui.drag_inset();
    ui.draw(vec![]);
    let saved = ui.store.scenes().unwrap();
    assert_eq!(saved.current().mask_count(), 1);
    let layer = saved.current().layers.last().unwrap();
    assert_eq!(
        layer.landscape,
        before.current().layers.last().unwrap().landscape
    );
    let rect = layer.masks[0];
    assert!(
        rect.x.abs_diff(312) <= 10 && rect.y.abs_diff(312) <= 12,
        "{rect:?}"
    );
    assert!(
        rect.w.abs_diff(500) <= 12 && rect.h.abs_diff(500) <= 15,
        "{rect:?}"
    );
    assert_eq!(ui.editor.ready(), Some(saved.current()));
    let pixels = &ui.editor.preview.as_ref().unwrap().pixels;
    assert_eq!(&pixels[(90 * 320 + 160) * 4..][..4], &[0, 0, 0, 255]);
    ui.click("撤销");
    assert_eq!(ui.store.scenes().unwrap(), before);
    ui.click("重做");
    assert_eq!(ui.store.scenes().unwrap(), saved);
    ui.click("重新框选");
    assert!(ui.editor.masks.active());
    ui.draw(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }]);
    assert!(!ui.editor.masks.active());
    assert_eq!(ui.store.scenes().unwrap(), saved);
    ui.click("重新框选");
    ui.drag_inset();
    assert_eq!(ui.store.scenes().unwrap().current().mask_count(), 1);
    ui.click("锁定");
    ui.click("遮挡上沿");
    assert_eq!(ui.store.scenes().unwrap().current().mask_count(), 1);
    ui.click("锁定");
    ui.click("遮挡上沿");
    assert_eq!(ui.store.scenes().unwrap().current().mask_count(), 2);
    ui.click("移除区域");
    assert_eq!(ui.store.scenes().unwrap().current().mask_count(), 1);
    let package = tmp.path().join("scene.orange-scene");
    store.export_scene(saved.current(), &package).unwrap();
    let restored = orange_program::scene::ImageStore::new(&tmp.path().join("other"));
    let scene = restored.import_scene(&package).unwrap();
    assert_eq!(&scene, saved.current());
    assert_eq!(std::fs::read(file).unwrap(), bytes);
    assert!(
        std::fs::read(package)
            .unwrap()
            .windows(bytes.len())
            .any(|w| w == bytes)
    );
}

#[test]
fn clean_view_compare_is_local_and_editing_is_undoable() {
    let mut ui = Ui::new();
    ui.ctx.style_mut(|s| s.animation_time = 0.);
    ui.click("+ 色块");
    let before = ui.store.scenes().unwrap();
    ui.click("净版录像隐藏");
    let after = ui.store.scenes().unwrap();
    assert!(after.current().layers.last().unwrap().overlay);
    ui.click("对比净版录像");
    ui.draw(vec![]);
    let preview = ui.editor.preview.as_ref().unwrap();
    assert_eq!(
        preview.clean.as_ref().unwrap().size(),
        preview.texture.size()
    );
    assert_ne!(preview.clean.as_ref().unwrap().id(), preview.texture.id());
    assert_eq!(ui.store.scenes().unwrap(), after);
    ui.click("撤销");
    assert_eq!(ui.store.scenes().unwrap(), before);
    ui.click("对比净版录像");
    ui.draw(vec![]);
    assert!(ui.editor.preview.as_ref().unwrap().clean.is_none());
}
#[test]
fn slideshow_editor_batch_reorder_rehearsal_and_undo_are_atomic() {
    use orange_program::scene::{
        ImageStore,
        motion::Clock,
        slideshow::{End, Show},
    };
    let mut ui = Ui::new();
    ui.ctx.style_mut(|s| s.animation_time = 0.);
    let dir = tempfile::tempdir().unwrap();
    let store = ImageStore::new(dir.path());
    ui.editor.media.use_store(store.clone());
    let file = |n: u8| {
        let p = dir.path().join(format!("private-{n}.png"));
        image::RgbaImage::from_pixel(32, 18, image::Rgba([n, 0, 128, 255]))
            .save(&p)
            .unwrap();
        p
    };
    let paths = vec![file(20), file(90), file(210)];
    let old = ui.store.scenes().unwrap();
    ui.editor
        .media
        .slides_with(&ui.ctx, 1, None, None, move || Some(paths));
    assert!(ui.editor.ready().is_none());
    ui.settle_media();
    let list = |ui: &Ui| -> Show {
        ui.store.scenes().unwrap().current().layers[1]
            .slideshow()
            .unwrap()
            .clone()
    };
    let added = list(&ui);
    assert_eq!(added.slides.len(), 3);
    ui.click("撤销");
    ui.settle_media();
    assert_eq!(ui.store.scenes().unwrap(), old);
    ui.click("重做");
    ui.settle_media();
    ui.click("图 2");
    assert_eq!(ui.editor.motion.clock(), Clock::Inspect(144000));
    assert_eq!(list(&ui), added);
    ui.click("图片前移");
    assert_eq!(list(&ui).slides[0], added.slides[1]);
    ui.click("5 秒");
    assert_eq!(list(&ui).slides[0].duration_ms, 5000);
    assert_eq!(list(&ui).slides[1].duration_ms, 3000);
    ui.click("全部同长");
    assert_eq!(list(&ui).duration_ms(), 15000);
    ui.click("播完隐藏");
    ui.click("上场时暂停");
    assert!(list(&ui).start_paused && list(&ui).end == End::Hide);
    ui.click("图 2");
    ui.click("移除本张");
    ui.settle_media();
    let trimmed = list(&ui);
    assert_eq!(trimmed.slides.len(), 2);
    let extra = file(100);
    ui.editor
        .media
        .slides_with(&ui.ctx, 1, Some((2, trimmed.clone())), None, move || {
            Some(vec![extra])
        });
    ui.settle_media();
    let appended = list(&ui);
    assert_eq!(appended.slides.len(), 3);
    assert_eq!(ui.editor.motion.clock(), Clock::Inspect(480000));
    let stale = file(11);
    ui.editor
        .media
        .slides_with(&ui.ctx, 1, Some((2, trimmed)), Some(1), move || {
            Some(vec![stale])
        });
    ui.settle_media();
    assert_eq!(list(&ui), appended);
    let replacement = file(222);
    ui.editor.media.slides_with(
        &ui.ctx,
        1,
        Some((2, appended.clone())),
        Some(2),
        move || Some(vec![replacement]),
    );
    ui.settle_media();
    let final_list = list(&ui);
    assert_eq!(appended.slides[..2], final_list.slides[..2]);
    assert_ne!(appended.slides[2].digest, final_list.slides[2].digest);
    let persisted = ui.store.scenes().unwrap();
    assert!(
        !serde_json::to_string(&persisted)
            .unwrap()
            .contains("private-")
    );
    ui.editor = Editor::new(persisted);
    ui.editor.media.use_store(store);
    ui.settle_media();
    assert_eq!(
        ui.editor.ready().unwrap().layers[1].slideshow(),
        Some(&final_list)
    );
    std::fs::remove_file(
        dir.path()
            .join("scene-images")
            .join(&final_list.slides[1].digest),
    )
    .unwrap();
    ui.click("重新校验图片");
    ui.settle_media();
    assert!(ui.editor.ready().is_none());
}

#[test]
fn editor_import_relink_and_text_preserve_the_original_layout() {
    let mut ui = Ui::new();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let path = root.join("商标.png");
    image::RgbaImage::from_pixel(36, 18, image::Rgba([240, 6, 12, 140]))
        .save(&path)
        .unwrap();
    let store = orange_program::scene::ImageStore::new(root);
    ui.editor.media.use_store(store.clone());
    let original = path.clone();
    ui.editor
        .media
        .import_with(&ui.ctx, 1, None, move || Some(original));
    assert!(ui.editor.ready().is_none());
    ui.settle_media();
    let layer = ui.editor.ready().unwrap().layers[1].clone();
    let Input::Image { digest, .. } = &layer.input else {
        panic!("imported layer missing")
    };
    let stored = root.join("scene-images").join(digest);
    assert!(stored.exists());
    let saved = ui.store.scenes().unwrap();
    assert!(!serde_json::to_string(&saved).unwrap().contains("商标.png"));
    std::fs::remove_file(&stored).unwrap();
    ui.click("重新校验图片");
    ui.settle_media();
    assert!(ui.editor.ready().is_none());
    ui.editor
        .media
        .import_with(&ui.ctx, 1, Some(layer.id), move || Some(path));
    ui.settle_media();
    assert_eq!(&ui.editor.ready().unwrap().layers[1], &layer);
    assert!(stored.exists());
    ui.click("+ 文字");
    ui.click(Canvas::Portrait.label());
    let persisted = ui.store.scenes().unwrap();
    assert!(
        matches!(&persisted.current().layers[2].input,Input::Text{text,..} if text=="直播标题")
    );
    ui.editor = Editor::new(persisted.clone());
    ui.editor.media.use_store(store);
    assert!(ui.editor.ready().is_none());
    ui.settle_media();
    assert_eq!(ui.editor.ready().unwrap(), persisted.current());
    let file = root.join("测试场景.orange-scene");
    let dest = file.clone();
    let export = ui.editor.ready().unwrap().clone();
    ui.editor
        .media
        .transfer_with(&ui.ctx, Some(export), move || Some(dest));
    ui.settle_media();
    assert!(file.is_file());
    let mut receiver = Ui::new();
    receiver
        .editor
        .media
        .use_store(orange_program::scene::ImageStore::new(
            &root.join("second-user"),
        ));
    receiver
        .editor
        .media
        .transfer_with(&receiver.ctx, None, move || Some(file));
    receiver.settle_media();
    let added = receiver.editor.ready().unwrap();
    assert_eq!(added.id, 3);
    assert_eq!(added.layers, persisted.current().layers);
    assert_eq!(receiver.store.scenes().unwrap().scenes.len(), 3);
    receiver.click("撤销");
    assert_eq!(receiver.store.scenes().unwrap().scenes.len(), 2);
}

#[test]
fn ticker_round_trips_through_room_edits_and_rehearsal_does_not_change_the_saved_text() {
    use orange_program::scene::{motion::Clock, ticker::Direction};
    let mut ui = Ui::new();
    ui.ctx.style_mut(|s| s.animation_time = 0.);
    ui.click("+ 滚动文字");
    ui.click("向右滚动");
    ui.click("从边缘进入");
    ui.click("循环滚动");
    ui.click("文字条底色");
    let saved = ui.store.scenes().unwrap();
    let l = &saved.current().layers[1];
    let t = l.ticker.unwrap();
    assert_eq!(t.direction, Direction::Right);
    assert!(t.from_edge && !t.repeat && t.background.is_none());
    assert_ne!(l.landscape.bounds, l.portrait.bounds);
    ui.click("动效起点");
    assert_eq!(ui.editor.motion.clock(), Clock::Inspect(0));
    ui.click("重播滚动");
    assert!(matches!(ui.editor.motion.clock(), Clock::Running(_)));
    ui.click("暂停动效");
    assert_eq!(ui.store.scenes().unwrap(), saved);
    ui.click("开启滚动文字");
    let plain = ui.store.scenes().unwrap();
    assert!(plain.current().layers[1].ticker.is_none());
    assert_eq!(plain.current().layers[1].input, l.input);
    ui.click("撤销");
    assert_eq!(ui.store.scenes().unwrap(), saved);
    let reopened = Editor::new(saved);
    assert!(matches!(reopened.motion.clock(), Clock::Running(_)));
    ui.click("+ 文字");
    ui.click("开启滚动文字");
    assert_eq!(
        ui.store.scenes().unwrap().current().layers[2].ticker,
        Some(Default::default())
    );
}
#[test]
fn timer_layer_rehearsal_is_local_and_the_opening_preset_keeps_the_original_scene() {
    use orange_program::scene::timer::Finish;
    let mut ui = Ui::new();
    ui.ctx.style_mut(|s| s.animation_time = 0.);
    ui.click("+ 计时器");
    ui.click("30 秒");
    ui.click("显示文字");
    let saved = ui.store.scenes().unwrap();
    assert_eq!(saved.current().countdowns().next(), Some((2, 30)));
    ui.click("查看归零");
    assert_eq!(
        ui.editor.motion.clock(),
        orange_program::scene::motion::Clock::Inspect(30 * 48000)
    );
    ui.click("预览最后 5 秒");
    ui.click("暂停计时与动效");
    assert_eq!(ui.store.scenes().unwrap(), saved);
    ui.click("画面正计时");
    let now = ui.store.scenes().unwrap();
    assert!(now.current().countdowns().next().is_none());
    assert!(
        matches!(&now.current().layers[1].input,Input::Timer{timer} if timer.finish==Finish::Zero)
    );
    ui.click("撤销");
    assert_eq!(ui.store.scenes().unwrap(), saved);
    ui.click("添加倒计时暖场");
    ui.settle_media();
    let deck = ui.store.scenes().unwrap();
    assert_eq!(deck.scenes[..saved.scenes.len()], saved.scenes);
    assert_eq!(deck.current().countdowns().next(), Some((12, 60)));
    if let Some(dir) = std::env::var_os("ORANGE_TEST_TIMER_EXAMPLE") {
        let folder = std::path::PathBuf::from(dir);
        orange_program::scene::ImageStore::new(&folder)
            .export_scene(deck.current(), &folder.join("DawnCountdown.orange-scene"))
            .unwrap();
        for (canvas, name, seconds) in [
            (Canvas::Landscape, "landscape", 15),
            (Canvas::Portrait, "portrait", 55),
        ] {
            let mut c = Compositor::prepare(deck.current(), canvas, false).unwrap();
            let [w, h] = c.size();
            let mut pixels = vec![0; w * h * 4];
            c.render(seconds * 48_000, &mut pixels);
            let path = folder.join(format!("{name}.png"));
            assert!(!path.exists());
            image::save_buffer(path, &pixels, w as u32, h as u32, image::ColorType::Rgba8).unwrap();
        }
    }
    assert_eq!(deck.current().layers.len(), MAX_LAYERS);
    assert!(ui.editor.ready().is_some());
}

#[test]
fn motion_keys_drag_independently_rehearse_copy_undo_and_reopen() {
    use orange_program::scene::motion::{Interpolation, Repeat};
    let mut ui = Ui::new();
    ui.ctx.style_mut(|s| s.animation_time = 0.);
    ui.click("+ 色块");
    ui.click("图层动效");
    ui.click("缩至右下角");
    ui.click("往返");
    ui.click("匀速");
    let last = |deck: &Deck| deck.current().layers.last().unwrap().clone();
    let initial = last(&ui.editor.deck);
    let t = initial.motion.get(Canvas::Landscape).unwrap();
    assert_eq!(t.keys[0].interpolation, Interpolation::Linear);
    assert_eq!(t.repeat, Repeat::PingPong);
    assert_eq!(t.keys[0].bounds.x, 650);
    assert!(initial.motion.portrait.is_none());
    ui.drag_inset();
    let moved = last(&ui.store.scenes().unwrap());
    assert_eq!(moved.landscape, initial.landscape);
    assert!(
        moved.motion.get(Canvas::Landscape).unwrap().keys[0]
            .bounds
            .x
            .abs_diff(250)
            <= 3
    );
    ui.click("撤销");
    assert_eq!(last(&ui.editor.deck), initial);
    ui.click("重做");
    assert_eq!(last(&ui.editor.deck), moved);
    ui.click("重播动效");
    ui.click("暂停动效");
    assert_eq!(last(&ui.store.scenes().unwrap()), moved);
    ui.click("复制动效到竖屏");
    ui.click("追加一帧");
    let stored = last(&ui.store.scenes().unwrap());
    assert_eq!(stored.motion.portrait, moved.motion.landscape);
    assert_eq!(
        stored.motion.get(Canvas::Landscape).unwrap().duration_ms(),
        2000
    );
    ui.click("删除当前关键帧");
    ui.click("移除本画幅动效");
    let restored = Editor::new(ui.store.scenes().unwrap());
    let after = last(&restored.deck);
    assert_eq!(after.motion.portrait, moved.motion.landscape);
    assert!(after.motion.landscape.is_none());
}

#[test]
fn moonlight_shadows_are_editable_on_both_layouts_and_can_be_undone() {
    let mut ui = Ui::new();
    let original = ui.editor.saved_scenes();
    ui.click("添加光影暖场");
    ui.settle_media();
    let saved = ui.store.scenes().unwrap();
    assert_eq!(&saved.scenes[..original.len()], original.as_slice());
    assert_eq!(saved.current().name, "月光电台 · 暖场");
    let moon = &saved.current().layers[0];
    assert!(moon.landscape.effects.shadow.is_some() && moon.portrait.effects.shadow.is_some());
    assert_ne!(moon.landscape.bounds, moon.portrait.bounds);
    assert_eq!(ui.editor.ready(), Some(saved.current()));
    ui.click("撤销");
    assert_eq!(ui.editor.saved_scenes(), original);
}

#[test]
fn built_in_dawn_is_appended_as_an_independent_motion_scene() {
    let mut ui = Ui::new();
    let original = ui.editor.saved_scenes();
    ui.click("添加动效示例");
    ui.settle_media();
    let saved = ui.store.scenes().unwrap();
    assert_eq!(&saved.scenes[..original.len()], original.as_slice());
    assert_eq!(saved.current().name, "橘色日出 · 暖场");
    assert!(
        saved
            .current()
            .layers
            .iter()
            .any(|l| l.motion.portrait.is_some())
    );
    ui.click("暂停动效");
    ui.click("动效起点");
    assert_eq!(ui.editor.ready(), Some(saved.current()));
    ui.click("撤销");
    assert_eq!(ui.editor.saved_scenes(), original);
}

#[test]
fn editor_drag_is_one_undo_step_and_locked_layers_stay_in_place() {
    let mut ui = Ui::new();
    ui.click("画中画");
    let original = ui.editor.ready().unwrap().clone();
    assert_eq!(original.id, 2);
    ui.drag_inset();
    let moved = ui.editor.ready().unwrap().clone();
    assert!(
        moved.layers[0].landscape.bounds.x.abs_diff(200) <= 2,
        "{:?}",
        moved.layers
    );
    assert_eq!(original.layers[0].portrait, moved.layers[0].portrait);
    ui.click("撤销");
    assert_eq!(ui.editor.ready().unwrap(), &original);
    ui.click("重做");
    assert_eq!(ui.editor.ready().unwrap(), &moved);
    ui.click("撤销");
    ui.click("锁定");
    ui.drag_inset();
    let layer = &ui.editor.ready().unwrap().layers[0];
    assert!(layer.locked);
    assert_eq!(layer.landscape, original.layers[0].landscape);
    assert_eq!(ui.store.scenes().unwrap(), ui.editor.deck);
}

#[test]
fn editor_keeps_canvas_layouts_separate_and_reopens_saved_draft() {
    let mut ui = Ui::new();
    ui.click("复制场景");
    ui.click("+ 色块");
    ui.click(Canvas::Portrait.label());
    ui.click("显示");
    let reopened = Editor::new(ui.store.scenes().unwrap());
    let scene = reopened.ready().unwrap();
    assert_eq!(scene.id, 3);
    assert_eq!(scene.layers.len(), 2);
    assert!(scene.layers[1].landscape.visible);
    assert!(!scene.layers[1].portrait.visible);
    ui.click("删除场景");
    assert_eq!(ui.store.scenes().unwrap().scenes.len(), 2);
}

#[test]
fn white_balance_picker_uses_the_preview_and_is_a_single_undoable_edit() {
    let mut ui = Ui::new();
    ui.ctx.style_mut(|s| s.animation_time = 0.);
    let mut deck = Deck::default();
    let mut scene = Scene::new(1, "Colour".into());
    scene
        .add(Input::Solid {
            rgb: [95, 135, 154],
        })
        .unwrap();
    deck.scenes[0] = scene;
    deck.selected = 1;
    ui.store.save_scenes(&mut ui.room, &deck).unwrap();
    ui.editor = Editor::new(ui.store.scenes().unwrap());
    for label in ["图层效果", "白平衡与中间调", "提亮中间调", "点选灰白参考…"]
    {
        ui.click(label);
    }
    assert!(ui.editor.pending() && ui.editor.ready().is_none());
    ui.click("取消取样");
    assert!(!ui.editor.balance.active());
    ui.click("点选灰白参考…");
    let before = ui.room.revision;
    let frame = ui.draw(vec![]);
    let id = ui.editor.preview.as_ref().unwrap().texture.id();
    let p = ui
        .ctx
        .tessellate(frame.shapes, frame.pixels_per_point)
        .into_iter()
        .find_map(|s| match s.primitive {
            egui::epaint::Primitive::Mesh(m) if m.texture_id == id => {
                Some(m.calc_bounds().center())
            }
            _ => None,
        })
        .unwrap();
    ui.draw(vec![Event::PointerMoved(p), button(p, true)]);
    ui.draw(vec![button(p, false)]);
    ui.draw(vec![]);
    assert_eq!(ui.room.revision, before + 1);
    assert!(!ui.editor.balance.active());
    let read = |ui: &Ui| {
        ui.store.scenes().unwrap().current().layers[0]
            .landscape
            .effects
            .balance
    };
    let correction = read(&ui);
    assert_eq!(correction.gamma, 130);
    assert!(correction.warmth > 0 && correction.tint > 0);
    assert!(
        ui.store.scenes().unwrap().current().layers[0]
            .portrait
            .effects
            .balance
            .neutral()
    );
    ui.click("撤销");
    assert_eq!(read(&ui).warmth, 0);
    ui.click("重做");
    assert_eq!(read(&ui), correction);
    ui.click("复制效果到竖屏");
    assert_eq!(
        ui.store.scenes().unwrap().current().layers[0]
            .portrait
            .effects
            .balance,
        correction
    );
    ui.click("还原色彩");
    assert!(read(&ui).neutral());
}

#[test]
fn effects_are_scoped_to_the_canvas_and_support_copy_undo_and_reset() {
    let mut ui = Ui::new();
    ui.ctx.style_mut(|s| s.animation_time = 0.);
    ui.click("+ 色块");
    ui.click("图层效果");
    ui.click("水平镜像");
    ui.click("右转 90°");
    ui.click("黑白");
    ui.click("圆角白边");
    ui.click("柔和阴影");
    ui.click("绿幕");
    let deck = ui.store.scenes().unwrap();
    let layer = deck.current().layers.last().unwrap();
    let fx = layer.landscape.effects;
    assert!(
        fx.mirror
            && fx.key.is_some()
            && fx.radius == 12
            && fx.border == 12
            && fx.saturation == -100
    );
    assert_eq!(fx.rotation, orange_program::scene::effects::Rotation::Right);
    assert_eq!(fx.shadow, Some(Default::default()));
    assert!(layer.portrait.effects.bypass());
    ui.click("复制效果到竖屏");
    assert_eq!(
        ui.store
            .scenes()
            .unwrap()
            .current()
            .layers
            .last()
            .unwrap()
            .portrait
            .effects,
        fx
    );
    ui.click("撤销");
    assert!(
        ui.store
            .scenes()
            .unwrap()
            .current()
            .layers
            .last()
            .unwrap()
            .portrait
            .effects
            .bypass()
    );
    ui.click("重置本画幅效果");
    assert!(
        ui.store
            .scenes()
            .unwrap()
            .current()
            .layers
            .last()
            .unwrap()
            .landscape
            .effects
            .bypass()
    );
}

#[test]
fn embedded_green_screen_example_appends_and_previews_without_capture() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = Ui::new();
    ui.editor
        .media
        .use_store(orange_program::scene::ImageStore::new(dir.path()));
    let old = ui.editor.deck.clone();
    ui.click("添加绿幕示例");
    let end = Instant::now() + Duration::from_secs(12);
    loop {
        ui.draw(vec![]);
        if ui.editor.deck.scenes.len() == old.scenes.len() + 1
            && ui.editor.ready().is_some()
            && ui.editor.preview.as_ref().is_some_and(|p| {
                p.pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[0] > 195 && p[1] > 120 && p[2] < 135)
                    .count()
                    > 1000
            })
        {
            break;
        }
        assert!(Instant::now() < end, "{}", ui.editor.error);
        std::thread::sleep(Duration::from_millis(15));
    }
    let deck = ui.store.scenes().unwrap();
    assert_eq!(deck.scenes[..old.scenes.len()], old.scenes);
    assert_eq!(deck.current().name, "小橘直播间");
    assert!(deck.current().bindings().is_empty() && deck.current().host().is_none());
    assert!(deck.current().clips().next().unwrap().1.repeat);
    let layer = &deck.current().layers[2];
    assert!(layer.landscape.effects.mirror && !layer.portrait.effects.mirror);
    assert!(layer.portrait.effects.key.is_some());
    ui.click("撤销");
    assert_eq!(ui.store.scenes().unwrap(), old);
}
fn hidden_camera(deck: &mut Deck, locked: bool) -> u32 {
    use orange_program::scene::capture::Target;
    let index = deck.selected_index();
    let scene = &mut deck.scenes[index];
    let id = scene
        .add(Input::Capture {
            source: Kind::Camera,
            target: Some(Target::Camera {
                group: "test-never-open".into(),
                stream: "sim".into(),
                max_width: 1280,
                fps: 30,
            }),
            standby_on_loss: true,
            stretch: false,
        })
        .unwrap();
    let layer = scene.layers.last_mut().unwrap();
    layer.locked = locked;
    layer.landscape.visible = false;
    layer.portrait.visible = false;
    id
}

fn bound_count(deck: &Deck) -> usize {
    deck.scenes
        .iter()
        .flat_map(|s| &s.layers)
        .filter(|l| {
            matches!(
                l.input,
                Input::Capture {
                    target: Some(_),
                    ..
                }
            )
        })
        .count()
}

#[test]
fn release_all_handles_locked_and_inactive_layers_and_cannot_be_undone() {
    let mut ui = Ui::new();
    let mut deck = Deck::default();
    hidden_camera(&mut deck, true);
    deck.create(true).unwrap();
    assert_eq!(bound_count(&deck), 2);
    assert!(deck.scenes.iter().all(|s| s.bindings().is_empty()));
    ui.editor = Editor::new(deck.clone());
    let mut earlier = deck.clone();
    earlier.scenes[0].name = "旧布局".into();
    ui.editor.undo.push(earlier);
    ui.editor.redo.push(deck);
    ui.click("解除全部预览绑定");
    assert_eq!(bound_count(&ui.editor.deck), 0);
    assert_eq!(bound_count(&ui.editor.saved), 0);
    assert!(
        ui.editor
            .undo
            .iter()
            .chain(&ui.editor.redo)
            .all(|d| bound_count(d) == 0)
    );
    ui.click("撤销");
    assert_eq!(ui.editor.deck.scenes[0].name, "旧布局");
    assert_eq!(bound_count(&ui.editor.deck), 0);
    ui.click("重做");
    assert_eq!(bound_count(&ui.editor.deck), 0);
    assert!(ui.editor.deck.current().layers.last().unwrap().locked);
}
#[test]
fn individual_release_survives_redo_and_keeps_the_other_layer() {
    let mut ui = Ui::new();
    let mut deck = Deck::default();
    hidden_camera(&mut deck, false);
    let selected = hidden_camera(&mut deck, false);
    ui.editor = Editor::new(deck.clone());
    ui.editor.undo.push(deck);
    ui.click("解除绑定");
    assert_eq!(bound_count(&ui.editor.deck), 1);
    assert_eq!(ui.editor.layer, Some(selected));
    ui.click("撤销");
    assert_eq!(bound_count(&ui.editor.deck), 1);
    ui.click("重做");
    assert_eq!(bound_count(&ui.editor.deck), 1);
    assert!(ui.editor.capture.frames.frames.is_empty());
}

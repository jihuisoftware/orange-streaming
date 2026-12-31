use super::*;
use egui::{Event, Pos2};
use orange_program::{
    canvas::Canvas,
    scene::{
        Compositor, Input, Rect, Scene,
        capture::{Frames, Kind, Target},
    },
};
use sha2::{Digest, Sha256};

#[cfg(windows)]
#[test]
#[ignore = "opens the release scene studio in a temporary profile and captures only its own window"]
fn release_scene_studio_window() {
    use std::{
        process::{Child, Command},
        thread,
        time::{Duration, Instant},
    };
    use windows::{
        Win32::UI::WindowsAndMessaging::{
            FindWindowW, GetClassNameW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
            PostMessageW, WM_CLOSE,
        },
        core::w,
    };
    struct TestChild(Child);
    impl Drop for TestChild {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let root = tempfile::tempdir().unwrap();
    let movie = std::env::var_os("ORANGE_SCENE_MOVIE").is_some();
    if movie {
        use orange_program::scene::media::Clip;
        let profile = root.path().join("Orange Streaming/SceneStudio");
        let (draft, mut deck) = Draft::open(&profile).unwrap();
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/capture/tests/media/pulses.mp4");
        let mut clip = Clip::new(ImageStore::new(&profile).import_clip(&file).unwrap());
        clip.repeat = true;
        let mut scene = Scene::new(1, "媒体校准".into());
        scene.add(Input::Media { clip }).unwrap();
        deck.append(scene).unwrap();
        draft.save(&deck).unwrap();
    }
    let mut app = TestChild(
        Command::new(std::env::var_os("ORANGE_SCENE_DESKTOP").unwrap())
            .arg("--scene-studio")
            .args(std::env::var_os("ORANGE_SCENE_SOUND").map(|_| "--mix-demo"))
            .args(std::env::var_os("ORANGE_SCENE_OUTPUT").map(|_| "--output"))
            .env("LOCALAPPDATA", root.path())
            .spawn()
            .unwrap(),
    );
    let until = Instant::now() + Duration::from_secs(20);
    let (window, target) = loop {
        assert!(
            app.0.try_wait().unwrap().is_none() && Instant::now() < until,
            "test window missing or masked by an existing studio"
        );
        thread::sleep(Duration::from_millis(100));
        unsafe {
            if let Ok(window) = FindWindowW(None, w!("Orange Streaming · 场景制作")) {
                let mut process = 0;
                let thread = GetWindowThreadProcessId(window, Some(&mut process));
                if process != app.0.id()
                    || thread == 0
                    || !IsWindowVisible(window).as_bool()
                    || IsIconic(window).as_bool()
                    || !root
                        .path()
                        .join("Orange Streaming/SceneStudio/draft.lock")
                        .is_file()
                {
                    continue;
                }
                let mut name = [0; 256];
                let n = GetClassNameW(window, &mut name);
                if n == 0 {
                    continue;
                }
                if std::env::var_os("ORANGE_TEST_STUDIO_COMPACT").as_deref()
                    == Some(std::ffi::OsStr::new("1"))
                {
                    use windows::Win32::UI::WindowsAndMessaging::{
                        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos,
                    };
                    SetWindowPos(
                        window,
                        None,
                        0,
                        0,
                        920,
                        730,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                    .unwrap();
                }
                break (
                    window,
                    Target::Window {
                        handle: window.0 as u64,
                        process,
                        thread,
                        class: String::from_utf16_lossy(&name[..n as usize]),
                    },
                );
            }
        }
    };
    thread::sleep(Duration::from_millis(1200));
    let mut inputs = orange_capture::Inputs::default();
    inputs.sync([(1, target)].into());
    inputs.wait_ready(Duration::from_secs(8)).unwrap();
    let until = Instant::now() + Duration::from_secs(15);
    let mut sampled = false;
    let mut marker = None;
    let mut started = None;
    loop {
        assert!(
            Instant::now() < until,
            "test bars never appeared in the studio"
        );
        thread::sleep(Duration::from_millis(150));
        let snap = inputs.sample();
        if let Some(frame) = snap.frames.get(&1) {
            let bars = frame
                .pixels()
                .filter(|p| p[0] > 175 && p[1] > 175 && p[2] < 65)
                .count();
            if !sampled && until.saturating_duration_since(Instant::now()) < Duration::from_secs(4)
            {
                let out = PathBuf::from(std::env::var_os("ORANGE_SCENE_WINDOW_PNG").unwrap())
                    .with_file_name(format!("diagnostic-{}.png", app.0.id()));
                println!(
                    "{} x {} · {} yellow pixels · {}",
                    frame.width(),
                    frame.height(),
                    bars,
                    out.display()
                );
                frame.save(out).unwrap();
                sampled = true;
            }
            if bars > 700 {
                if movie {
                    // Look for the moving orange marker within the video, away
                    // from the top toolbar. A frozen first texture cannot pass.
                    let (sum, count) = frame
                        .enumerate_pixels()
                        .filter(|(_, y, p)| {
                            *y > frame.height() / 2
                                && p[0] > 205
                                && (65..145).contains(&p[1])
                                && p[2] < 55
                        })
                        .fold((0u64, 0u64), |(sum, n), (x, _, _)| {
                            (sum + u64::from(x), n + 1)
                        });
                    if count < 100 {
                        continue;
                    }
                    let x = sum / count;
                    let first = *marker.get_or_insert(x);
                    let time = started.get_or_insert_with(Instant::now);
                    if time.elapsed() < Duration::from_millis(340) || first.abs_diff(x) < 22 {
                        continue;
                    }
                    println!("Decoded movie marker travelled from {first} to {x}");
                }
                let out = PathBuf::from(std::env::var_os("ORANGE_SCENE_WINDOW_PNG").unwrap());
                assert!(!out.exists());
                frame.save(&out).unwrap();
                println!(
                    "Window {} x {} · {} yellow pixels · {}",
                    frame.width(),
                    frame.height(),
                    bars,
                    out.display()
                );
                break;
            }
        }
    }
    drop(inputs);
    orange_capture::wait_for_video_shutdown(Duration::from_secs(5)).unwrap();
    println!("All capture threads joined before closing test window");
    assert!(
        root.path()
            .join("Orange Streaming/SceneStudio/draft.lock")
            .is_file()
    );
    unsafe {
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        assert_eq!(process, app.0.id());
        PostMessageW(
            Some(window),
            WM_CLOSE,
            Default::default(),
            Default::default(),
        )
        .unwrap();
    }
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = app.0.try_wait().unwrap() {
            println!("Standalone window exited {status}");
            assert!(status.success());
            break;
        }
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn exclusive_and_atomic_draft_never_replaces_bad_input() {
    let dir = tempfile::tempdir().unwrap();
    let (draft, mut deck) = Draft::open(dir.path()).unwrap();
    assert!(Draft::open(dir.path()).is_err());
    deck.create(false).unwrap();
    draft.save(&deck).unwrap();
    deck.selected = 0;
    assert!(draft.save(&deck).is_err());
    drop(draft);
    let (draft, saved) = Draft::open(dir.path()).unwrap();
    assert_eq!(saved.current().id, 3);
    let path = draft.path.clone();
    drop(draft);
    fs::write(&path, b"{").unwrap();
    assert!(Studio::new(dir.path()).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"{");
}

pub(crate) fn close_to_background(root: &std::path::Path, panel: crate::production::Panel) {
    let mut studio = Studio::new(root).unwrap();
    studio.production = panel;
    let ctx = egui::Context::default();
    let draw_close = |studio: &mut Studio| {
        let mut input = egui::RawInput {
            focused: true,
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(1120., 1250.),
            )),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let output = ctx.run(input, |ctx| studio.draw(ctx));
        assert!(
            output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::ViewportCommand::CancelClose))
        );
        assert!(studio.closing && !studio.keep_consent);
    };
    let consent = "我确认关闭窗口后继续采集和输出";
    let keep = "后台继续并关闭窗口";
    draw_close(&mut studio);
    interact(&ctx, &mut studio, &[keep, consent, "返回编辑"], "结束本场");
    assert!(!studio.closing && !studio.production.background_exit().1);
    draw_close(&mut studio);
    interact(&ctx, &mut studio, &[consent, keep], "");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(8);
    loop {
        let out = ctx.run(Default::default(), |ctx| studio.draw(ctx));
        if out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|cmd| matches!(cmd, egui::ViewportCommand::Close))
        {
            assert!(studio.discard && studio.production.background_exit().1);
            return;
        }
        assert!(std::time::Instant::now() < until, "{:?}", studio.keep_error);
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

pub(super) fn interact(ctx: &egui::Context, desk: &mut Studio, labels: &[&str], expected: &str) {
    let mut draw = |events: Vec<Event>| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(1120., 1250.),
                )),
                events,
                ..Default::default()
            },
            |ctx| desk.draw(ctx),
        )
    };
    let mut find = |events: &[Event], title: &str| {
        let output = draw(events.to_vec());
        if title.is_empty() {
            return Pos2::ZERO;
        }
        output
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.job.text == title
                {
                    let r = t.visual_bounding_rect().intersect(s.clip_rect);
                    if r.is_positive() {
                        return Some(r.center());
                    }
                }
                None
            })
            .unwrap_or_else(|| panic!("missing {title}"))
    };
    find(&[], "");
    for &label in labels {
        find(&[], "");
        let pos = find(&[], label);
        let click = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        find(&[Event::PointerMoved(pos), click(true)], "");
        find(&[click(false)], "");
    }

    find(&[], expected);
}
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn opens_independent_recording_archive_without_starting_output() {
    let dir = tempfile::tempdir().unwrap();
    let mut studio = Studio::new(dir.path()).unwrap();
    let ctx = egui::Context::default();
    assert!(!studio.archive.visible());
    interact(&ctx, &mut studio, &["场次与录像"], "场次记录");
    assert!(studio.archive.visible());
    assert!(!studio.production.busy());
    assert!(!studio.editor.pending());
}

#[test]
fn presenter_workshop_edits_are_local_and_do_not_auto_start_on_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let mut studio = Studio::new(dir.path()).unwrap();
    let ctx = egui::Context::default();
    interact(
        &ctx,
        &mut studio,
        &["虚拟主持", "本场启用主持", "使用示例节目"],
        "播报台词",
    );
    assert!(!studio.production.busy());
    let saved = fs::read(dir.path().join("presenter.json")).unwrap();
    let plan: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    assert!(plan["sheet"]["items"].as_array().unwrap().len() >= 2);
    assert_eq!(plan["sheet"]["review_answers"], true);
    assert!(plan.get("enabled").is_none());
    interact(&ctx, &mut studio, &["商品与知识"], "新建资料");
    drop(studio);
    let mut reopened = Studio::new(dir.path()).unwrap();
    assert!(!reopened.production.busy());
    interact(
        &egui::Context::default(),
        &mut reopened,
        &["虚拟主持"],
        "播报台词",
    );
    assert_eq!(fs::read(dir.path().join("presenter.json")).unwrap(), saved);
}
#[test]
fn independent_mixer_keeps_an_unsaved_take_but_detaches_sources_on_scene_change() {
    let dir = tempfile::tempdir().unwrap();
    let mut studio = Studio::new(dir.path()).unwrap();
    let ctx = egui::Context::default();
    interact(&ctx, &mut studio, &[], "音频共享自检");
    interact(&ctx, &mut studio, &[], "麦克风静音保护自检");
    interact(
        &ctx,
        &mut studio,
        &["调音台", "测试音 440 Hz", "测试音 660 Hz", "试录 10 秒"],
        "停止试录",
    );
    std::thread::sleep(std::time::Duration::from_millis(155));
    interact(&ctx, &mut studio, &[], "断开预览音频");
    assert!(studio.editor.pending());
    interact(&ctx, &mut studio, &["新建场景"], "保存 WAV…");
    assert!(studio.editor.pending());
    interact(&ctx, &mut studio, &["丢弃试录"], "测试音 440 Hz");
    assert!(!studio.editor.pending());
    interact(
        &ctx,
        &mut studio,
        &["测试音 440 Hz", "断开预览音频"],
        "测试音 440 Hz",
    );
    assert!(!studio.editor.pending());
    let bytes = fs::read_to_string(&studio.draft.path).unwrap();
    assert!(!bytes.contains("microphone") && !bytes.contains("sound") && !bytes.contains("system"));
}

#[test]
fn independent_window_edits_unbound_camera_and_reopens_as_template() {
    let dir = tempfile::tempdir().unwrap();
    let mut desk = Studio::new(dir.path()).unwrap();
    let ctx = egui::Context::default();
    interact(
        &ctx,
        &mut desk,
        &[
            "新建场景",
            "+ 摄像头",
            "来源中断时整场切备用并静音",
            "200 ms",
        ],
        "导出场景模板",
    );
    assert!(!desk.editor.pending());
    assert!(desk.editor.ready().is_none());
    drop(desk);
    let (_draft, deck) = Draft::open(dir.path()).unwrap();
    let s = deck.current();
    assert_eq!(s.id, 3);
    assert_eq!(s.layers.len(), 1);
    assert_eq!(s.layers[0].video_delay_ms, 200);
    assert!(s.guards_capture() && s.bindings().is_empty());
    assert!(matches!(
        s.layers[0].input,
        Input::Capture {
            source: Kind::Camera,
            target: None,
            ..
        }
    ));
}

pub(super) fn fixture(store: &ImageStore) -> Scene {
    let data = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/templates/OrangeLive.orange-scene"
    ));
    let mut scene = store.import_scene_from(&data[..]).unwrap();
    scene.name = "小橘 · 跨平台场景".into();
    let media = &mut scene.layers[2];
    media.landscape.visible = false;
    media.portrait.visible = false;
    media.locked = true;
    scene
        .add(Input::Capture {
            source: Kind::Camera,
            stretch: false,
            standby_on_loss: true,
            target: None,
        })
        .unwrap();
    let camera = scene.layers.last_mut().unwrap();
    camera.video_delay_ms = 120;
    camera.capture_size = Some([1280, 720]);
    camera.masks.push(Rect {
        x: 50,
        y: 20,
        w: 250,
        h: 120,
    });
    camera.landscape.bounds = Rect {
        x: 78,
        y: 720,
        w: 170,
        h: 174,
    };
    camera.portrait.bounds = Rect {
        x: 100,
        y: 812,
        w: 186,
        h: 147,
    };
    camera.landscape.crop = Rect {
        x: 90,
        y: 0,
        w: 820,
        h: 950,
    };
    scene
        .add(Input::Avatar {
            digest: duck().content_digest().unwrap().into(),
        })
        .unwrap();
    let avatar = scene.layers.last_mut().unwrap();
    avatar.landscape.bounds = Rect {
        x: 515,
        y: 172,
        w: 420,
        h: 640,
    };
    avatar.portrait.bounds = Rect {
        x: 150,
        y: 464,
        w: 700,
        h: 352,
    };
    scene.validate().unwrap();
    scene
}
pub(super) fn duck() -> Asset {
    Asset::Builtin {
        id: "orange-duck".into(),
    }
}
pub(super) fn edit(scene: &mut Scene) {
    let Input::Text { text, .. } = &mut scene.layers[6].input else {
        panic!("missing title")
    };
    *text = "你好，欢迎回到直播间".into();
    scene.layers[7].portrait.crop = Rect {
        x: 80,
        y: 50,
        w: 810,
        h: 900,
    };
    scene.layers[8].landscape.bounds.x = 540;
}
pub(super) fn local_camera(scene: &mut Scene) {
    let Input::Capture { target, .. } = &mut scene.layers[7].input else {
        panic!("missing camera")
    };
    *target = Some(Target::Camera {
        group: "test-device-never-transfer".into(),
        stream: "test-stream-never-transfer".into(),
        max_width: 1280,
        fps: 25,
    });
    assert_eq!(scene.bindings().len(), 1);
}
pub(super) fn no_native_data(bytes: &[u8]) {
    for id in [
        "test-device-never-transfer",
        "test-stream-never-transfer",
        "LOCALAPPDATA",
        "rtmp://",
        "rtmps://",
    ] {
        assert!(
            !bytes.windows(id.len()).any(|w| w == id.as_bytes()),
            "{id} escaped"
        )
    }
}
#[test]
fn portable_round_trip_preserves_original_hidden_media_and_discards_bindings() {
    let dirs = [(); 3].map(|_| tempfile::tempdir().unwrap());
    let [a, b, c] = dirs.each_ref().map(|dir| ImageStore::new(dir.path()));
    let mut expected = fixture(&a);
    let mut original = expected.clone();
    local_camera(&mut original);
    let out = dirs[0].path().join("第一次导出.orange-scene");
    a.export_scene(&original, &out).unwrap();
    no_native_data(&fs::read(&out).unwrap());
    let mut imported = b.import_scene(&out).unwrap();
    assert_eq!(imported, expected);
    edit(&mut imported);
    edit(&mut expected);
    local_camera(&mut imported);
    let mut deck = Deck::default();
    deck.append(imported).unwrap();
    let (draft, _) = Draft::open(dirs[1].path()).unwrap();
    draft.save(&deck).unwrap();
    no_native_data(&fs::read(&draft.path).unwrap());
    drop(draft);
    let (_draft, saved) = Draft::open(dirs[1].path()).unwrap();
    assert!(saved.current().bindings().is_empty());
    let back = dirs[1].path().join("返回.orange-scene");
    b.export_scene(saved.current(), &back).unwrap();
    assert!(b.export_scene(saved.current(), &back).is_err());
    let mut received = c.import_scene(&back).unwrap();
    expected.id = saved.selected;
    assert_eq!(received, expected);
    assert!(received.bind(Default::default()).is_err());
    let file = received.media_files().into_iter().next().unwrap();
    assert_eq!(
        fs::read(a.media_path(file).unwrap()).unwrap(),
        fs::read(c.media_path(file).unwrap()).unwrap()
    );
    fs::write(c.media_path(file).unwrap(), b"broken").unwrap();
    let rejected = dirs[2].path().join("invalid.orange-scene");
    assert!(c.export_scene(&received, &rejected).is_err());
    assert!(!rejected.exists());
}

/// Run once per machine. A successful run records the actual native OS and CPU.
/// No flags or file names supplied by the sender are interpreted as device bindings.
#[test]
#[ignore = "requires a native avatar worker and separate handoff directories"]
fn native_scene_exchange() {
    let stage = std::env::var("ORANGE_EXCHANGE_STAGE").unwrap();
    assert!(matches!(stage.as_str(), "send" | "edit" | "verify"));
    let path = |name: &str| PathBuf::from(std::env::var_os(name).unwrap());
    let out = path("ORANGE_EXCHANGE_OUT");
    fs::create_dir(&out).unwrap();
    let sandbox = tempfile::tempdir().unwrap();
    let reference = tempfile::tempdir().unwrap();
    let store = ImageStore::new(sandbox.path());
    let mut expected = fixture(&ImageStore::new(reference.path()));
    let mut scene = if stage == "send" {
        fixture(&store)
    } else {
        let next = store.import_scene(&path("ORANGE_EXCHANGE_IN")).unwrap();
        if stage == "verify" {
            edit(&mut expected);
        }
        // Studio assigns new scene ids but preserves layer identities.
        assert_eq!(next.id, 3);
        expected.id = 3;
        assert_eq!(next, expected);
        next
    };
    assert!(scene.bindings().is_empty());
    assert!(scene.bind(Default::default()).is_err());
    if stage == "edit" {
        edit(&mut scene);
    }
    local_camera(&mut scene);
    let (draft, mut deck) = Draft::open(sandbox.path()).unwrap();
    deck.append(scene).unwrap();
    draft.save(&deck).unwrap();
    no_native_data(&fs::read(&draft.path).unwrap());
    drop(draft);
    let (_draft, deck) = Draft::open(sandbox.path()).unwrap();
    let scene = deck.current();
    assert!(scene.bindings().is_empty());
    let bundle = out.join("studio.orange-scene");
    store.export_scene(scene, &bundle).unwrap();
    let bytes = fs::read(&bundle).unwrap();
    no_native_data(&bytes);
    let worker = path("ORANGE_EXCHANGE_WORKER");
    let pictures = store.load(scene).unwrap();
    let mut actors = Vec::new();
    for (id, _) in BUILTINS {
        let asset = Asset::Builtin { id: id.into() };
        let digest = asset.content_digest().unwrap().to_owned();
        let mut scene = scene.clone();
        let Input::Avatar { digest: key } = &mut scene.layers.last_mut().unwrap().input else {
            panic!("expected avatar layer")
        };
        *key = digest.clone();
        scene.validate().unwrap();
        let feed = orange_avatar::layer::Feed::launch(worker.clone(), asset, 480).unwrap();
        feed.wait_ready(std::time::Duration::from_secs(15)).unwrap();
        let frame = feed.latest().unwrap();
        let mut frames = Frames::new();
        scene.place_host(&mut frames, frame.for_mouth(0));
        let mut results = Vec::new();
        for (canvas, name) in [(Canvas::Landscape, "wide"), (Canvas::Portrait, "tall")] {
            let mut mixer = Compositor::with_pictures(&scene, canvas, false, &pictures).unwrap();
            let [w, h] = mixer.size();
            let mut px = vec![0; w * h * 4];
            mixer.render_frames(0, &mut px, &Frames::new());
            let before = px.clone();
            mixer.render_frames(0, &mut px, &frames);
            assert!(before.iter().zip(&px).filter(|(a, b)| a != b).count() > 10_000);
            if let Some(label) = &frame.credit {
                let plain = px.clone();
                label.paint_rgba(w as u32, h as u32, &mut px).unwrap();
                assert!(plain != px, "model credit was not drawn");
            }
            let file = if id == "orange-duck" {
                format!("{name}.png")
            } else {
                format!("{id}-{name}.png")
            };
            results.push(file.clone());
            image::save_buffer(
                out.join(&file),
                &px,
                w as u32,
                h as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }

        if id == "seed-san" {
            assert!(frame.credit.is_some());
        }
        actors.push(serde_json::json!({"id":id,"digest":digest,"pid":frame.pid,"credit":frame.credit.as_ref().map(|label|label.text()),"files":results}));
    }
    let report = serde_json::json!({
        "stage":stage,"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "version":env!("CARGO_PKG_VERSION"),"sha256":format!("{:x}",Sha256::digest(&bytes)),
        "camera_bound":false,"camera_is_placeholder":true,"hidden_video_decoded":false,
        "actors":actors,"scene":scene
    });
    fs::write(
        out.join("result.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("Scene exchange evidence {}", out.display());
}

#[cfg(windows)]
#[test]
#[ignore = "opens two release studio windows with an isolated synthetic profile"]
fn release_two_studio_windows_hold_separate_drafts() {
    use std::{
        process::{Child, Command},
        thread,
        time::{Duration, Instant},
    };
    use windows::{
        Win32::UI::WindowsAndMessaging::{
            FindWindowW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
        },
        core::HSTRING,
    };
    struct Window(Child);
    impl Drop for Window {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let base = tempfile::tempdir().unwrap();
    let root = base.path().join("Orange Streaming/SceneStudio");
    fs::create_dir_all(&root).unwrap();
    let title = |id| format!("隔离自检 {}-{id}", std::process::id());
    rooms::Catalog::edit(&root, Some((1, "默认直播间")), &title(1)).unwrap();
    let (catalog, _) = rooms::Catalog::edit(&root, None, &title(2)).unwrap();
    let exe = std::env::var_os("ORANGE_SCENE_DESKTOP").unwrap();
    let open = |id| {
        let mut process = Command::new(&exe);
        process
            .env("LOCALAPPDATA", base.path())
            .arg("--scene-studio");
        if id == 2 {
            process.args(["--studio-room", "2"]);
        }
        let mut child = Window(process.spawn().unwrap());
        let name = HSTRING::from(format!("Orange Streaming · 场景制作 · {}", title(id)));
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            assert!(
                child.0.try_wait().unwrap().is_none() && Instant::now() < end,
                "missing room {id}"
            );
            thread::sleep(Duration::from_millis(100));
            unsafe {
                if let Ok(hwnd) = FindWindowW(None, &name) {
                    let mut pid = 0;
                    GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    if pid == child.0.id() && IsWindowVisible(hwnd).as_bool() {
                        return (child, hwnd);
                    }
                }
            }
        }
    };
    let close = |mut child: Window, hwnd| {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            assert_eq!(pid, child.0.id());
            PostMessageW(Some(hwnd), WM_CLOSE, Default::default(), Default::default()).unwrap();
        }
        let until = Instant::now() + Duration::from_secs(12);
        loop {
            if let Some(status) = child.0.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            assert!(Instant::now() < until);
            thread::sleep(Duration::from_millis(80));
        }
    };
    let (a, wa) = open(1);
    let (mut b, wb) = open(2);
    let second = catalog.path(&root, 2).unwrap();
    assert!(Draft::open(&root).is_err() && Draft::open(&second).is_err());
    close(a, wa);
    assert!(Draft::open(&root).is_ok());
    assert!(b.0.try_wait().unwrap().is_none() && Draft::open(&second).is_err());
    close(b, wb);
    assert!(Draft::open(&second).is_ok());
    println!("Both named windows opened, default exited first and each released its own draft");
}

#[test]
fn dock_resize_keeps_preview_and_output_separate_and_compact_sources_editable() {
    exercise_dock(cfg!(target_os = "macos"));
}

#[test]
fn dock_resize_accounts_for_the_extra_capture_notice() {
    exercise_dock(!cfg!(target_os = "macos"));
}

fn exercise_dock(show_notice: bool) {
    let dir = tempfile::tempdir().unwrap();
    let mut studio = Studio::new(dir.path()).unwrap();
    let ctx = egui::Context::default();
    interact(&ctx, &mut studio, &["录制与推流"], "检查本场设置");
    let mut frame = |w: f32, h: f32, events: Vec<Event>| {
        let output = ctx.run(
            egui::RawInput {
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(w, h))),
                events,
                ..Default::default()
            },
            |ctx| studio.draw_with_capture_notice(ctx, show_notice),
        );
        let mut labels = std::collections::BTreeMap::new();
        let mut images = Vec::new();
        for item in output.shapes {
            match item.shape {
                egui::Shape::Text(t) => {
                    let bounds = t.visual_bounding_rect();
                    // Fonts have different ink heights. Require the complete
                    // action label to fit, even on the compact layout.
                    if matches!(t.galley.job.text.as_str(), "选择录像目录…" | "添加推流目标")
                        && !item.clip_rect.contains_rect(bounds)
                    {
                        continue;
                    }
                    let rect = bounds.intersect(item.clip_rect);
                    if rect.is_positive() {
                        labels.insert(t.galley.job.text.clone(), rect);
                    }
                }
                shape if shape.texture_id() != egui::TextureId::default() => {
                    images.push((shape.visual_bounding_rect(), item.clip_rect));
                }
                _ => {}
            }
        }
        (labels, images)
    };
    for (w, h) in [
        (1120., 740.),
        (720., 530.),
        (720., 480.),
        (920., 630.),
        (1600., 900.),
        (1120., 740.),
    ] {
        for _ in 0..3 {
            frame(w, h, vec![]);
        }
        let (text, images) = frame(w, h, vec![]);
        let (canvas, clip) = images
            .iter()
            .find(|(area, _)| area.width() > 150.)
            .unwrap_or_else(|| panic!("missing draft texture at {w}x{h}: {images:?}"));
        let setup = text["节目源"];
        eprintln!("Dock {w}x{h} notice={show_notice} canvas={canvas:?} viewport={clip:?}");
        assert!(
            canvas.right() < setup.left() && setup.right() < w,
            "{canvas:?} {setup:?} at {w}"
        );
        assert!(
            clip.intersect(*canvas).height() >= canvas.height() * 0.9,
            "{canvas:?} clipped by {clip:?} at {w}"
        );
        assert!((canvas.aspect_ratio() - 16. / 9.).abs() < 0.02);
        assert!(text.contains_key("场景预览"));
        for action in ["选择录像目录…", "添加推流目标"] {
            let rect = text
                .get(action)
                .unwrap_or_else(|| panic!("missing {action} at {w}x{h}: {text:?}"));
            assert!(
                rect.right() <= w && rect.bottom() <= h,
                "clipped {action} at {w}x{h}: {rect:?}"
            );
        }
    }
    let mut click = |label: &str| {
        frame(1120., 740., vec![]);
        let (labels, _) = frame(1120., 740., vec![]);
        let pos = labels
            .get(label)
            .unwrap_or_else(|| panic!("missing {label}"))
            .center();
        for pressed in [true, false] {
            frame(
                1120.,
                740.,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    };
    click("+ 添加图层");
    click("+ 色块");
    click("添加推流目标");
    for _ in 0..3 {
        frame(1120., 740., vec![]);
    }
    let (labels, _) = frame(1120., 740., vec![]);
    assert!(labels.contains_key("1 路推流"));
    assert!(labels.contains_key("转到图层属性"));
    assert!(
        studio.editor.saved_scenes()[0]
            .layers
            .iter()
            .any(|l| matches!(l.input, Input::Solid { .. }))
    );
    assert!(!studio.production.busy());
    assert!(!studio.editor.pending());
}

use super::*;
use crate::speech::{Progress, Speech};

#[test]
#[ignore = "opens an isolated room database and publishes a genuine Blender re-export via the native binding panel"]
fn artist_publishes_blender_reexport_and_recovers_previous_selection() {
    let file = PathBuf::from(std::env::var_os("ORANGE_TEST_BLENDER_GLB").unwrap());
    let output = PathBuf::from(std::env::var_os("ORANGE_TEST_ARTIST_EXPORT").unwrap());
    assert!(
        !output.exists(),
        "use a new output directory for the artist trial"
    );
    std::fs::create_dir(&output).unwrap();
    let Import::Configure(mut mapping) = Import::inspect(&file, Default::default()).unwrap() else {
        panic!("GLB bypassed binding panel")
    };
    assert_eq!(mapping.source.report.skins, 1);
    assert_eq!(mapping.source.report.materials.len(), 7);
    assert_eq!(mapping.settings.idle.as_deref(), Some("StudioIdle"));
    assert_eq!(mapping.settings.greet.as_deref(), Some("Hello"));
    assert_eq!(mapping.settings.blink.as_ref().unwrap().name, "Blink");
    let Some(orange_avatar::authoring::Mouth::Joint {
        node,
        axis,
        degrees,
    }) = &mut mapping.settings.mouth
    else {
        panic!("missing jaw")
    };
    assert_eq!(node, "StudioFox/Hips/Spine/Chest/Neck/Head/Jaw");
    *axis = [0.57, 0., -0.82];
    *degrees = 34.;
    mapping.settings.attribution = "Orange Streaming · 原创示例，允许修改和播出".into();
    mapping.settings.id = "artist-puppet".into();
    mapping.settings.version = "2".into();
    let mut db = RoomStore::open().unwrap();
    let mut room = db.load().unwrap();
    let ctx = egui::Context::default();
    let mut actors = Characters::open(&db, &ctx).unwrap();
    let old = actors.key().to_owned();
    actors.mapping = Some(mapping);
    let screen = |actors: &mut Characters, db: &mut RoomStore, room: &mut Room, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 1300.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| actors.controls(ui, db, room));
            },
        )
    };
    let click = |actors: &mut Characters, db: &mut RoomStore, room: &mut Room, label: &str| {
        screen(actors, db, room, vec![]);
        let frame = screen(actors, db, room, vec![]);
        let point = frame
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.job.text == label
                {
                    let rect = t.visual_bounding_rect().intersect(s.clip_rect);
                    rect.is_positive().then_some(rect.center())
                } else {
                    None
                }
            })
            .expect("visible authoring action");
        let button = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        screen(
            actors,
            db,
            room,
            vec![egui::Event::PointerMoved(point), button(true)],
        );
        screen(actors, db, room, vec![button(false)]);
    };
    let settle = |actors: &mut Characters, db: &mut RoomStore, room: &mut Room| {
        let end = Instant::now() + Duration::from_secs(20);
        while actors.importing.is_some() {
            screen(actors, db, room, vec![]);
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    click(&mut actors, &mut db, &mut room, "检查绑定并生成试播图");
    settle(&mut actors, &mut db, &mut room);
    assert_eq!(db.characters().unwrap().1, old);
    let (checked, preview) = actors.pending.as_ref().expect("three live pose samples");
    assert_eq!(preview.len(), 3);
    let digest = checked.asset.digest.clone();
    let portable = checked.pack.export_new(&output).unwrap();
    assert!(checked.pack.export_new(&output).is_err());
    assert_eq!(Pack::from_directory(&portable).unwrap().digest(), digest);
    click(&mut actors, &mut db, &mut room, "发布此版本并用于本房间");
    settle(&mut actors, &mut db, &mut room);
    assert_eq!(actors.key(), digest);
    assert_eq!(db.characters().unwrap().1, digest);
    let prior_name = actors
        .catalog
        .iter()
        .find(|e| e.key == old)
        .unwrap()
        .name
        .clone();
    click(
        &mut actors,
        &mut db,
        &mut room,
        &format!("恢复上次选择：{prior_name}"),
    );
    assert_eq!(db.characters().unwrap().1, old);
    assert_eq!(
        RoomStore::open().unwrap().prior_character().unwrap(),
        Some(digest)
    );
    eprintln!(
        "Native GLB review, publication, portable export and room rollback passed: {}",
        portable.display()
    );
}

#[test]
fn operator_checks_real_poses_before_publishing_vrm() {
    let sample =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/characters/seed-san/Seed-san.vrm");
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("published");
    let checked = Checked::read(&sample, orange_avatar::Framing::UpperBody).unwrap();
    assert!(!library.exists());
    assert_eq!(checked.frames.len(), 3);
    assert_ne!(checked.frames[0].pixels, checked.frames[1].pixels);
    assert_ne!(checked.frames[0].pixels, checked.frames[2].pixels);
    let upper = checked.publish(&library).unwrap();
    let full = Checked::read(&sample, orange_avatar::Framing::Full)
        .unwrap()
        .publish(&library)
        .unwrap();
    assert_eq!(upper.id, full.id);
    assert_ne!(upper.version, full.version);
    for version in [upper, full] {
        assert_eq!(
            Pack::from_directory(&library.join(&version.digest))
                .unwrap()
                .digest(),
            version.digest
        );
    }
}

#[test]
#[ignore = "requires Windows Mandarin voice, audio device, and ORANGE_TEST_AVATAR_WORKER"]
fn one_mandarin_utterance_drives_both_native_previews() {
    let exe = PathBuf::from(std::env::var_os("ORANGE_TEST_AVATAR_WORKER").unwrap());
    let voice = Speech::with_monitor_muted(true);
    voice.speak("欢迎来到动物主播工作室。").unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut peak = (0, 0);
    let mut end = 0;
    'audio: loop {
        for event in voice.updates() {
            match event {
                Progress::Playing { mouth, sample_48k } => {
                    end = end.max(sample_48k);
                    if mouth > peak.1 {
                        peak = (sample_48k, mouth);
                    }
                }
                Progress::Finished => break 'audio,
                Progress::Failed(e) => panic!("{e}"),
            }
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(end > peak.0 && peak.1 > 10);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        for id in ["orange-duck", "copper-fox", "seed-san"] {
            let mut worker = Worker::open(&exe, &Asset::Builtin { id: id.to_owned() })
                .await
                .unwrap();
            let cue = |sample_48k, mouth| FrameRequest {
                sample_48k,
                mouth,
                blink: false,
                greeting: false,
                greeting_ms: 0,
                greeting_strength: None,
            };
            let neutral = worker.frame(cue(0, 0)).await.unwrap().image;
            let voiced = worker.frame(cue(peak.0, peak.1)).await.unwrap().image;
            let finished = worker.frame(cue(end, 0)).await.unwrap().image;
            assert_ne!(neutral.pixels, voiced.pixels);
            assert_eq!(neutral.pixels, finished.pixels);
            eprintln!(
                "{id}: mouth {} at sample {}, neutral at {}",
                peak.1, peak.0, end
            );
        }
    });
}

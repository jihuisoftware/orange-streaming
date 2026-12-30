use super::super::file::{Import, encode, save};
use super::*;
use serde_json::json;

fn layouts() -> [Scene; 2] {
    [
        Scene::new(1, "private-a".into()),
        Scene::new(2, "private-b".into()),
    ]
}

#[test]
fn versioned_file_carries_only_text_settings_and_link_references() {
    let d = tempfile::tempdir().unwrap();
    let filename = d.path().join("提词稿 1");
    let mut s = sample();
    let scenes = layouts();
    s.scroll.size = 45;
    s.scroll.rate = 23;
    s.jump(2);
    s.scroll.play();
    let data = encode(&s, &scenes, false).unwrap();
    let json: Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(json["version"], 1);
    assert_eq!(json["text"], s.draft);
    assert_eq!(json["links"].as_array().unwrap().len(), 2);
    assert_eq!(json.as_object().unwrap().len(), 5);
    for (i, link) in json["links"].as_array().unwrap().iter().enumerate() {
        assert_eq!(link.as_object().unwrap().len(), 3);
        assert_eq!(link["section"], i + 1);
        assert_eq!(link["scene_id"], i + 1);
        assert_eq!(link["scene_sha256"].as_str().unwrap().len(), 64);
    }
    assert!(!json.to_string().contains("private-"));
    save(&filename, &data, false).unwrap();
    let file = filename.with_extension("orange-prompt");
    assert!(save(&file, b"wrong", false).is_err());
    assert!(save(&file, b"wrong", true).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), data);
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    let import = Import::read(&file).unwrap();
    let mut other = Panel::default();
    import.install(&mut other, &scenes, false).unwrap();
    assert_eq!(other.index, 0);
    assert!(other.mode == Mode::Single && !other.scroll.playing() && !other.reading);
    assert_eq!((other.scroll.size, other.scroll.rate), (45, 23));
    assert_eq!(encode(&other, &scenes, false).unwrap(), data);
    assert!(encode(&other, &scenes[..1], false).is_err());
    let plain = encode(&other, &[], true).unwrap();
    assert_eq!(plain, s.draft.as_bytes());
    save(&filename, &plain, true).unwrap();
    let text = Import::read(&filename.with_extension("txt")).unwrap();
    assert!(text.plain);
    text.install(&mut other, &[], false).unwrap();
    assert!(other.sections.iter().all(|p| p.scene.is_none()));
    assert_eq!((other.scroll.size, other.scroll.rate), (45, 23));
}

#[test]
fn an_edit_during_review_preserves_the_entire_current_manuscript() {
    let mut scenes = layouts();
    let import = Import::parse(&encode(&sample(), &scenes, false).unwrap(), false).unwrap();
    assert!(import.check(&scenes).iter().all(|v| v.2));
    let mut old = sample();
    old.scroll.size = 52;
    old.scroll.rate = 70;
    old.draft = "本次旧稿".into();
    old.sections = sections(&old.draft).unwrap();
    old.sections[0].scene = Some(1);
    old.scroll.play();
    scenes[1].background = [3, 2, 1];
    assert!(import.install(&mut old, &scenes, false).is_err());
    assert_eq!(old.draft, "本次旧稿");
    assert_eq!(old.sections[0].scene, Some(1));
    assert!(old.scroll.playing() && old.mode == Mode::Scenes);
    assert_eq!(old.generation, 0);
    import.install(&mut old, &scenes, true).unwrap();
    assert!(old.mode == Mode::Single && !old.scroll.playing());
    assert_eq!(old.generation, 1);
    assert_eq!((old.scroll.size, old.scroll.rate), (52, 70));
    assert!(old.sections.iter().all(|p| p.scene.is_none()));
    assert_eq!(old.draft, sample().draft);
}

#[test]
fn bounded_text_input_handles_bom_and_platform_newlines() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("SCRIPT.TXT");
    std::fs::write(&path, "\u{feff}第一行\r\n第二行\r\n\r\n收尾\r").unwrap();
    let imported = Import::read(&path).unwrap();
    assert_eq!(imported.count, 2);
    assert_eq!(imported.text(), "第一行\n第二行\n\n收尾\n");
    for invalid in [
        vec![255],
        b"\0test".to_vec(),
        vec![b'x'; 256 * 1024 + 1],
        vec![b' '; 20],
        vec![b'x'; 4001],
    ] {
        std::fs::write(&path, invalid).unwrap();
        assert!(Import::read(&path).is_err());
    }
    let folder = d.path().join("folder.txt");
    std::fs::create_dir(&folder).unwrap();
    assert!(Import::read(&folder).is_err());
    assert!(Import::read(&d.path().join("x.mp4")).is_err());
}

#[test]
fn rejects_duplicates_unknown_fields_invalid_links_and_unsupported_settings() {
    let data = encode(&sample(), &layouts(), false).unwrap();
    let good: Value = serde_json::from_slice(&data).unwrap();
    let bad = |v: &Value| assert!(Import::parse(&serde_json::to_vec(v).unwrap(), false).is_err());
    for (key, value) in [
        ("version", json!(2)),
        ("mode", json!("scenes")),
        ("font_size", json!(19)),
        ("font_size", json!(65)),
        ("lines_per_minute", json!(121)),
        ("lines_per_minute", json!(3)),
        ("text", json!("\u{0}")),
        ("links", Value::Null),
    ] {
        let mut v = good.clone();
        v[key] = value;
        bad(&v);
    }
    for (key, value) in [
        ("scene_id", json!(0)),
        ("scene_id", json!(2)),
        ("section", json!(2)),
        ("section", json!(0)),
        ("section", json!(4)),
        ("scene_sha256", json!("Z".repeat(64))),
        ("path", json!("local")),
    ] {
        let mut v = good.clone();
        v["links"][0][key] = value;
        bad(&v);
    }
}

// Exercise the exact companion file against the installed room and the
// worker's confirmed visits. The existing scene-card test checks both
// receivers, their audio and the independent recording.
#[cfg(any(windows, target_os = "macos"))]
impl Panel {
    pub(in crate::production) fn load_street_guide(&mut self, scenes: &[Scene]) {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/templates/PetStreet.orange-prompt");
        Import::read(&path)
            .unwrap()
            .install(self, scenes, false)
            .unwrap();
        self.prepare().unwrap();
        self.visible = true;
        self.mode = Mode::Scenes;
    }
    pub(in crate::production) fn verify_street_stop(
        &mut self,
        ctx: &egui::Context,
        scenes: &[Scene],
        state: &crate::production::worker::State,
        expected: usize,
    ) {
        let frame = ctx.run(
            egui::RawInput {
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000., 780.),
                )),
                ..Default::default()
            },
            |ctx| {
                self.show(ctx, 2, scenes, None, Feed::studio(state));
            },
        );
        assert_eq!(self.index + 1, expected);
        let phrase = ["花店刚开门", "小狗把球", "花篮旁边", "今天就逛到"][self.index];
        assert!(!state.snapshot.to_string().contains(phrase));
        assert!(frame.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(t)
            if t.galley.text().contains(phrase) && t.visual_bounding_rect().intersect(shape.clip_rect).is_positive())));
    }
}

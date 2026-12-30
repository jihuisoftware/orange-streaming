use super::*;
use crate::scene::{
    Deck,
    capture::Target,
    media::Trim,
    motion::{Interpolation, Key, Repeat, Track},
    timer::Timer,
};

fn sample() -> Scene {
    let mut scene = Scene::new(18, "private title".into());
    scene
        .add(Input::Text {
            text: "private body".into(),
            size: 64,
            rgb: [5, 7, 10],
        })
        .unwrap();
    scene.layers[0].ticker = Some(crate::scene::ticker::Ticker {
        speed: 208,
        background: None,
        repeat: false,
        ..Default::default()
    });
    scene.layers[0].locked = true;
    scene.layers[0].landscape.visible = false;
    scene.layers[0].portrait.visible = false;
    scene
        .add(Input::Image {
            digest: "a".repeat(64),
            stretch: true,
        })
        .unwrap();
    let mut clip = Clip::new(MediaFile {
        digest: "b".repeat(64),
        format: Format::Mp4,
    });
    clip.subtitles = Some(Box::new(Subtitles {
        file: MediaFile {
            digest: "c".repeat(64),
            format: Format::Srt,
        },
        shift_ms: 4321,
        landscape: Default::default(),
        portrait: Default::default(),
    }));
    clip.trim = Trim {
        start_ms: 12345,
        end_ms: Some(22345),
    };
    clip.fades.audio.in_ms = 520;
    clip.sends.stream = false;
    clip.repeat = true;
    for _ in 0..2 {
        scene.add(Input::Media { clip: clip.clone() }).unwrap();
    }
    scene.layers[2].portrait.bounds = Rect {
        x: 110,
        y: 40,
        w: 610,
        h: 750,
    };
    scene.layers[2].masks.push(Rect::FULL);
    scene.layers[2].motion.portrait = Some(Box::new(Track {
        start_opacity: 0,
        repeat: Repeat::Loop,
        keys: vec![Key {
            at_ms: 400,
            bounds: Rect::FULL,
            opacity: 100,
            interpolation: Interpolation::Smooth,
        }],
    }));
    scene
        .add(Input::Avatar {
            digest: "d".repeat(64),
        })
        .unwrap();
    scene
        .add(Input::Timer {
            timer: Timer {
                finish: Finish::Message {
                    text: "private timer".into(),
                },
                ..Default::default()
            },
        })
        .unwrap();
    scene
        .add(Input::Capture {
            source: Kind::Window,
            standby_on_loss: true,
            stretch: false,
            target: Some(Target::Window {
                handle: 8923254,
                process: 321,
                thread: 421,
                class: "private window".into(),
            }),
        })
        .unwrap();
    scene.layers[6].video_delay_ms = 110;
    scene.layers[6].capture_size = Some([960, 540]);
    scene.add(Input::Pattern).unwrap();
    scene.tone = true;
    scene
}

#[test]
fn transfer_has_no_source_names_identifiers_messages_cues_or_device_handles() {
    let tmp = tempfile::tempdir().unwrap();
    let source = sample();
    let path = tmp.path().join("set.orange-layout");
    let t = Blueprint::from_scenes(&[source.clone(), source.clone()]).unwrap();
    t.save(&path).unwrap();
    let raw = std::fs::read_to_string(&path).unwrap();
    for item in [
        "private",
        "aaaaaaaaaa",
        "bbbbbbbbbb",
        "cccccccccc",
        "dddddddddd",
        "digest",
        "8923254",
        "12345",
        "4321",
        "target",
        "path",
        "filename",
    ] {
        assert!(!raw.contains(item), "{item}");
    }
    assert!(t.save(&path).is_err());
    assert_eq!(raw, std::fs::read_to_string(&path).unwrap());
    let read = Blueprint::open(&path).unwrap();
    assert_eq!(
        read.roles(),
        [
            Role::Text,
            Role::Image,
            Role::Video,
            Role::Subtitles,
            Role::Presenter,
            Role::EndMessage,
            Role::Text,
            Role::EndMessage
        ]
    );
    let values = vec![
        Some(Binding::Text("local title".into())),
        Some(Binding::Image("1".repeat(64))),
        Some(Binding::Media(MediaFile {
            format: Format::Mp4,
            digest: "2".repeat(64),
        })),
        Some(Binding::Media(MediaFile {
            format: Format::Srt,
            digest: "3".repeat(64),
        })),
        Some(Binding::Presenter("4".repeat(64))),
        Some(Binding::Text("Ready".into())),
        Some(Binding::Omit),
        Some(Binding::Omit),
    ];
    let mut deck = Deck::default();
    let before = deck.clone();
    assert_eq!(
        read.append(&mut deck, &[Some("A".into()), Some("B".into())], &values),
        Ok(2)
    );
    assert_eq!(deck.scenes[..2], before.scenes);
    let result = deck.current();
    assert_eq!(result.name, "A");
    assert!(!result.tone && result.bindings().is_empty());
    assert_eq!(result.layers[2].motion, source.layers[2].motion);
    assert_eq!(result.layers[2].portrait, source.layers[2].portrait);
    assert_eq!(result.masks_for(&result.layers[3]), [Rect::FULL]);
    assert_eq!(result.layers[6].video_delay_ms, 110);
    assert_eq!(result.layers[6].capture_size, Some([960, 540]));
    assert!(result.layers[0].locked);
    assert_eq!(result.layers[0].ticker, source.layers[0].ticker);
    assert!(matches!(&result.layers[0].input,Input::Text{text,..} if text=="local title"));
    for (_, c) in result.clips() {
        assert_eq!(c.file.digest, "2".repeat(64));
        assert_eq!(c.subtitles.as_ref().unwrap().shift_ms, 0);
        assert!(c.audio.muted && c.repeat && !c.sends.stream && c.trim.full());
        assert_eq!(c.fades.audio.in_ms, 520);
    }
    assert!(
        matches!(&deck.scenes[3].layers[4].input,Input::Timer{timer} if timer.finish==Finish::Zero)
    );
}

#[test]
fn wrong_slot_missing_or_oversized_selections_leave_room_unchanged() {
    let source = sample();
    let template = Blueprint::from_scenes(&[Scene::new(1, "A".into()), source]).unwrap();
    let mut deck = Deck::default();
    let mut values = vec![Some(Binding::Omit); template.roles().len()];
    let names = [Some("A".into()), Some("B".into())];
    for value in [
        None,
        Some(Binding::Media(MediaFile {
            format: Format::Wav,
            digest: "1".repeat(64),
        })),
    ] {
        values[2] = value;
        let old = deck.clone();
        assert!(template.append(&mut deck, &names, &values).is_err());
        assert_eq!(deck, old);
    }
    template
        .append(&mut deck, &[names[0].clone(), None], &values)
        .unwrap();
    values[2] = Some(Binding::Omit);
    while deck.scenes.len() < MAX_SCENES - 1 {
        deck.create(false).unwrap();
    }
    let old = deck.clone();
    assert!(template.append(&mut deck, &names, &values).is_err());
    assert_eq!(deck, old);
}

#[test]
fn reject_invalid_references_unknown_fields_and_trailing_bytes_before_binding() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("bad.orange-layout");
    let doc = Blueprint::from_scenes(&[sample()]).unwrap();
    let clean = serde_json::to_value(&doc.0).unwrap();
    for n in 0..9 {
        let mut v = clean.clone();
        let layers = &mut v["scenes"][0]["layers"];
        match n {
            0 => layers[1]["source"]["slot"] = 0.into(),
            1 => layers[1]["source"]["slot"] = 3.into(),
            2 => layers[1]["source"]["digest"] = "a".repeat(64).into(),
            3 => layers[6]["source"]["target"] = "window".into(),
            4 => layers[0]["source"]["text"] = "untrusted".into(),
            5 => layers[7]["source"]["file"] = "unexpected".into(),
            6 => layers[1]["landscape"]["bounds"]["w"] = 0.into(),
            7 => v["slots"].as_array_mut().unwrap().push("image".into()),
            _ => v["version"] = 42.into(),
        }
        std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
        assert!(Blueprint::open(&path).is_err(), "case {n}");
    }
    std::fs::write(&path, format!("{clean} xxx")).unwrap();
    assert!(Blueprint::open(&path).is_err());
    std::fs::write(&path, vec![b' '; MAX_BYTES + 1]).unwrap();
    assert!(Blueprint::open(&path).is_err());
}

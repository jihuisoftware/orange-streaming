use super::*;

fn choose(ids: &[u32]) -> Selection {
    Selection {
        source: 1,
        layers: ids.iter().copied().collect(),
        ..Default::default()
    }
}
fn deck() -> Deck {
    Deck {
        selected: 2,
        ..Default::default()
    }
}

#[test]
fn layer_reuse_preserves_stacking_and_never_replaces_the_destination() {
    let mut d = deck();
    let src = &mut d.scenes[0];
    src.add(Input::Solid { rgb: [20, 50, 30] }).unwrap();
    src.layers[0].landscape.opacity = 0;
    src.layers[1].locked = true;
    src.layers[1].overlay = true;
    src.layers.swap(0, 1);
    src.tone = true;
    let before = d.clone();
    let p = choose(&[1, 2]).prepare(&d).unwrap();
    assert_eq!(d, before);
    assert_eq!(p.first, 1);
    assert_eq!(p.scene.layers[0], d.current().layers[0]);
    assert_eq!(p.scene.name, d.current().name);
    assert!(!p.scene.tone);
    for (i, original) in before.scenes[0].layers.iter().enumerate() {
        let mut expected = original.clone();
        expected.id = 2 + i as u32;
        assert_eq!(p.scene.layers[i + 1], expected);
    }
    d.scenes[1] = p.scene;
    let mut same = choose(&[2]);
    same.source = 2;
    let mut result = same.prepare(&d).unwrap().scene;
    assert_eq!(result.layers[3].id, 4);
    assert_eq!(result.add(Input::Pattern).unwrap(), 5);
}

#[test]
fn layer_reuse_rejects_stale_selections_and_invalid_groups_atomically() {
    let mut d = deck();
    assert!(choose(&[]).prepare(&d).is_err());
    assert!(choose(&[1, 93]).prepare(&d).is_err());
    d.scenes[0]
        .add(Input::Avatar {
            digest: "a".repeat(64),
        })
        .unwrap();
    d.scenes[1]
        .add(Input::Avatar {
            digest: "b".repeat(64),
        })
        .unwrap();
    let original = d.clone();
    assert!(choose(&[1, 2]).prepare(&d).is_err());
    assert_eq!(original, d);
    d.scenes[1].next_layer = u32::MAX - 1;
    assert!(choose(&[1, 2]).prepare(&d).is_err());
    d.scenes[1] = original.scenes[1].clone();
    while d.scenes[1].layers.len() < MAX_LAYERS {
        d.scenes[1].add(Input::Pattern).unwrap();
    }
    assert!(choose(&[1]).prepare(&d).is_err());
}

const PATCH: Rect = Rect {
    x: 200,
    y: 300,
    w: 400,
    h: 150,
};

#[test]
fn layer_reuse_requires_each_local_capture_binding_and_carries_protection() {
    use crate::scene::capture::{Kind, Target};
    let mut d = deck();
    let src = &mut d.scenes[0];
    for fps in [15, 30] {
        src.add(Input::Capture {
            source: Kind::Camera,
            target: Some(Target::Camera {
                group: "private-device".into(),
                stream: "port".into(),
                max_width: 1280,
                fps,
            }),
            standby_on_loss: true,
            stretch: false,
        })
        .unwrap();
    }
    src.layers[1].masks.push(PATCH);
    src.layers[2].video_delay_ms = 200;
    let mut pick = choose(&[3]);
    let unbound = pick.prepare(&d).unwrap();
    let new = &unbound.scene.layers[1];
    assert_eq!(new.video_delay_ms, 200);
    assert_eq!(new.masks, [PATCH]);
    assert!(
        new.needs_capture()
            && unbound.scene.bindings().is_empty()
            && unbound.scene.guards_capture()
    );
    assert_eq!((unbound.unbound, unbound.carried_masks), (1, 1));
    pick.keep_bindings.insert(3);
    let local = pick.prepare(&d).unwrap();
    assert_eq!(local.scene.bindings()[&2], d.scenes[0].bindings()[&3]);
    assert_eq!(local.unbound, 0);
    assert_eq!(local.scene.layers[1].masks, [PATCH]);
    let wire = serde_json::to_string(&local.scene).unwrap();
    assert!(!wire.contains("private-device"));
    assert!(
        serde_json::from_str::<Scene>(&wire)
            .unwrap()
            .bindings()
            .is_empty()
    );
    let mut hidden = d.clone();
    let layer = &mut hidden.scenes[0].layers[2];
    layer.landscape.visible = false;
    layer.portrait.visible = false;
    assert!(
        hidden.scenes[0]
            .masks_for(&hidden.scenes[0].layers[2])
            .is_empty()
    );
    let copied = pick.prepare(&hidden).unwrap();
    assert!(!copied.scene.layers[1].needs_capture());
    assert_eq!(copied.scene.layers[1].masks, [PATCH]);
    assert!(copied.scene.bindings().is_empty());
    pick.keep_bindings.insert(2);
    assert!(pick.prepare(&d).is_err());
    pick.layers.insert(2);
    let all = pick.prepare(&d).unwrap();
    assert_eq!(all.carried_masks, 0);
    assert_eq!(all.scene.masks_for(&all.scene.layers[2]), [PATCH]);
    if let Input::Capture { target, .. } = &mut d.scenes[0].layers[2].input {
        *target = None;
    }
    assert!(pick.prepare(&d).is_err());
    let mut bad = choose(&[1]);
    bad.keep_bindings.insert(1);
    assert!(bad.prepare(&d).is_err());
}

fn still(code: char) -> Input {
    Input::Image {
        digest: code.to_string().repeat(64),
        stretch: false,
    }
}

#[test]
fn layer_reuse_tracks_page_specific_masks_and_detects_new_coverage() {
    use crate::scene::slideshow::{Show, Slide};
    let mut d = deck();
    d.scenes[1].add(still('b')).unwrap();
    let src = &mut d.scenes[0];
    src.add(still('a')).unwrap();
    src.layers[1].masks.push(PATCH);
    src.add(Input::Slideshow {
        show: Show {
            slides: ["a", "b"]
                .map(|key| Slide {
                    digest: key.repeat(64),
                    duration_ms: 1500,
                })
                .to_vec(),
            ..Default::default()
        },
    })
    .unwrap();
    let subset = choose(&[3]).prepare(&d).unwrap();
    assert_eq!(subset.scene.layers[2].masks, [PATCH]);
    assert_eq!(
        (
            subset.extended_slides,
            subset.carried_masks,
            subset.affected_peers
        ),
        (1, 1, 1)
    );
    let all = choose(&[2, 3]).prepare(&d).unwrap();
    assert_eq!(
        (all.extended_slides, all.carried_masks, all.affected_peers),
        (0, 0, 0)
    );
    let slide = &all.scene.layers[3];
    assert_eq!(all.scene.page_masks(slide, &"a".repeat(64)), [PATCH]);
    assert!(all.scene.page_masks(slide, &"b".repeat(64)).is_empty());
}

#[test]
fn layer_reuse_never_drops_excess_masks_to_make_a_partial_copy() {
    let mut d = deck();
    let src = &mut d.scenes[0];
    for _ in 0..3 {
        src.add(still('c')).unwrap();
    }
    src.layers[1].masks = (0..MAX_MASKS)
        .map(|i| Rect {
            x: 10 * i as u16,
            ..PATCH
        })
        .collect();
    src.layers[2].masks.push(PATCH);
    let saved = d.clone();
    assert!(choose(&[4]).prepare(&d).is_err());
    assert_eq!(saved, d);
    let all = choose(&[2, 3, 4]).prepare(&d).unwrap();
    assert_eq!(
        all.scene.masks_for(&all.scene.layers[3]).len(),
        MAX_MASKS + 1
    );
}
#[test]
fn layer_reuse_keeps_media_identity_and_can_silence_only_the_copy() {
    use crate::scene::media::{Clip, Format, MediaFile};
    let mut d = deck();
    let mut clip = Clip::new(MediaFile {
        digest: "4".repeat(64),
        format: Format::Mp4,
    });
    clip.repeat = true;
    clip.sends.recording = false;
    clip.audio.percent = 62;
    let media = Input::Media { clip: clip.clone() };
    d.scenes[0].add(media.clone()).unwrap();
    d.scenes[1].add(media).unwrap();
    let mut pick = choose(&[2]);
    let normal = pick.prepare(&d).unwrap();
    assert_eq!(normal.shared_audio, 1);
    assert_eq!(normal.scene.media_files().len(), 1);
    assert_eq!(normal.scene.clips().last().unwrap().1, &clip);
    pick.silence_media = true;
    let quiet = pick.prepare(&d).unwrap();
    let mut items = quiet.scene.clips();
    assert_eq!(items.next().unwrap().1, &clip);
    let copy = items.next().unwrap().1;
    assert_eq!(copy.source_key(), clip.source_key());
    assert_eq!(copy.sends.destinations(), [false; 3]);
    assert_eq!(copy.audio.percent, 62);
}

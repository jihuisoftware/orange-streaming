use super::*;
use orange_program::scene::{
    Input,
    capture::{Kind, Target},
};

fn sample() -> Scene {
    let mut s = Scene::new(1, "private-scene-name".into());
    s.add(Input::Capture {
        source: Kind::Window,
        stretch: true,
        standby_on_loss: false,
        target: Some(Target::Window {
            handle: 101,
            process: 789,
            thread: 990,
            class: "private-window-class".into(),
        }),
    })
    .unwrap();
    s
}
fn live() -> Value {
    json!({"mode":"scene","source":"publishing","session_id":"local-test",
       "standby":{"active":false,"pending":false,"revision":2},
       "scene":{"version":5,"pending":false,"media_pending":false}})
}

#[test]
fn slideshow_end_roundtrip_matches_order_and_never_persists_stop_approval() {
    use orange_program::scene::slideshow::{End, Show, Slide};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("finish.orange-playlist");
    let mut scene = Scene::new(2, "Presentation".into());
    scene
        .add(Input::Slideshow {
            show: Show {
                slides: vec![
                    Slide {
                        digest: "a".repeat(64),
                        duration_ms: 500,
                    },
                    Slide {
                        digest: "b".repeat(64),
                        duration_ms: 950,
                    },
                ],
                end: End::Hold,
                ..Default::default()
            },
        })
        .unwrap();
    let hold = Hold::SlideshowEnd {
        layer: 1,
        duration_ms: 1450,
    };
    let mut p = Panel {
        entries: vec![Entry {
            hold,
            ..Entry::new(2)
        }],
        rounds: 1,
        ..Default::default()
    };
    let mut s = live();
    let mut scenes = [scene];
    assert!(p.freeze(&scenes, &s).is_err());
    s["scene"]["slideshows"] = json!({"end_trigger":true,"pending":false});
    s["scene"]["playlist_finish"] = true.into();
    p.review = Some(p.freeze(&scenes, &s).unwrap());
    p.end_after_last = true;
    assert_eq!(
        preset::Preset::snapshot(&p, &scenes)
            .unwrap()
            .minimum_room_reader(),
        "0.2.136"
    );
    p.save(&path, &scenes).unwrap();
    p.submit(&scenes, &s, |request| {
        assert_eq!(request["playlist"]["finish_after"], json!(hold));
        true
    })
    .unwrap();
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(!raw.contains("finish_after") && !raw.contains(&"a".repeat(64)));
    let mut restored = Panel::default();
    restored.load(&path, &scenes).unwrap();
    assert!(!restored.end_after_last);
    assert_eq!(restored.entries[0].hold, hold);
    assert!(restored.freeze(&scenes, &s).unwrap().payload["playlist"]["finish_after"].is_null());
    if let Input::Slideshow { show } = &mut scenes[0].layers[0].input {
        show.slides.reverse();
    }
    assert!(restored.load(&path, &scenes).is_err());
    if let Input::Slideshow { show } = &mut scenes[0].layers[0].input {
        show.slides[0].duration_ms += 1;
    }
    assert!(restored.freeze(&scenes, &s).is_err());
}
#[test]
fn timer_hold_roundtrips_without_stop_permission_and_rejects_stale_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("clock.orange-playlist");
    let mut scene = Scene::new(1, "clock".into());
    scene
        .add(Input::Timer {
            timer: Default::default(),
        })
        .unwrap();
    let mut plan = Panel::default();
    let mut entry = Entry::new(1);
    entry.hold = Hold::Countdown {
        layer: 1,
        seconds: 60,
    };
    plan.entries.push(entry);
    plan.rounds = 1;
    let mut s = live();
    s["scene"]["playlist_finish"] = true.into();
    let scenes = [scene];
    let preset = preset::Preset::snapshot(&plan, &scenes).unwrap();
    assert_eq!(preset.minimum_room_reader(), "0.2.121");
    plan.save(&path, &scenes).unwrap();
    let mut next = Panel::default();
    next.load(&path, &scenes).unwrap();
    assert_eq!(next.entries, plan.entries);
    assert!(!next.end_after_last);
    let frozen = next.freeze(&scenes, &s).unwrap();
    assert!(frozen.payload["playlist"]["finish_after"].is_null());
    assert_eq!(
        frozen.payload["playlist"]["items"][0]["hold"]["kind"],
        "countdown"
    );
    let mut edited = scenes;
    if let Input::Timer { timer } = &mut edited[0].layers[0].input {
        timer.countdown = Some(20);
    }
    assert!(next.load(&path, &edited).is_err());
    assert!(next.freeze(&edited, &s).is_err());
}

#[test]
fn consent_to_end_is_bound_to_one_finite_review_and_never_exported() {
    let dir = tempfile::tempdir().unwrap();
    let scenes = orange_program::scene::Deck::default().scenes;
    let mut s = live();
    let mut p = Panel {
        rounds: 1,
        entries: vec![Entry::new(scenes[0].id)],
        ..Default::default()
    };
    p.end_after_last = true;
    assert!(p.finish_condition(&s).is_err());
    s["scene"]["playlist_finish"] = true.into();
    p.rounds = 0;
    assert!(p.finish_condition(&s).is_err());
    p.rounds = 1;
    p.review = Some(p.freeze(&scenes, &s).unwrap());
    let file = dir.path().join("local.orange-playlist");
    p.save(&file, &scenes).unwrap();
    let preset = std::fs::read_to_string(&file).unwrap();
    assert!(!preset.contains("finish_after") && !preset.contains("end_after_last"));
    p.submit(&scenes, &s, |request| {
        assert_eq!(
            request["playlist"]["finish_after"],
            json!({"kind":"seconds","seconds":10})
        );
        true
    })
    .unwrap();
    assert!(!p.end_after_last);
    let mut other = Panel::default();
    other.load(&file, &scenes).unwrap();
    other.review = Some(other.freeze(&scenes, &s).unwrap());
    other
        .submit(&scenes, &s, |request| {
            assert!(request["playlist"].get("finish_after").is_none());
            true
        })
        .unwrap();
    p.review = Some(p.freeze(&scenes, &s).unwrap());
    p.end_after_last = true;
    p.entries[0].hold = Hold::Seconds { seconds: 50 };
    assert!(
        p.submit(&scenes, &s, |_| panic!("unreviewed hold"))
            .is_err()
    );
    assert!(!p.end_after_last);
    p.review = Some(p.freeze(&scenes, &s).unwrap());
    p.end_after_last = true;
    let mut replacement = s.clone();
    replacement["session_id"] = "replacement".into();
    assert!(
        p.submit(&scenes, &replacement, |_| panic!("different show"))
            .is_err()
    );
    assert!(!p.end_after_last);
    p.end_after_last = true;
    p.clear_review();
    assert!(!p.end_after_last);
}

#[test]
fn a_late_final_card_is_only_valid_when_the_show_stays_on_air() {
    let (mut panel, scenes, _, mut s) = linked();
    s["scene"]["playlist_finish"] = true.into();
    panel
        .entries
        .last_mut()
        .unwrap()
        .cue
        .as_mut()
        .unwrap()
        .delay_seconds = 10;
    assert!(panel.freeze(&scenes, &s).is_ok());
    panel.end_after_last = true;
    assert!(panel.finish_condition(&s).is_err());
}

#[test]
fn portable_list_omits_names_and_bindings_and_refuses_mismatched_scenes() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("list.orange-playlist");
    let scene = sample();
    let mut panel = Panel {
        entries: vec![Entry::new(1); 2],
        rounds: 3,
        ..Default::default()
    };
    panel.save(&file, std::slice::from_ref(&scene)).unwrap();
    assert!(panel.save(&file, std::slice::from_ref(&scene)).is_err());
    let text = std::fs::read_to_string(&file).unwrap();
    for private in [
        "private-scene-name",
        "private-window-class",
        "process",
        "thread",
        "handle",
        "captures",
        "session_id",
        "stream_key",
    ] {
        assert!(!text.contains(private));
    }
    let mut wire: Scene = serde_json::from_value(json!(scene)).unwrap();
    assert!(wire.bindings().is_empty());
    panel.entries.clear();
    panel.load(&file, std::slice::from_ref(&wire)).unwrap();
    assert_eq!(panel.entries.len(), 2);
    assert_eq!(panel.rounds, 3);
    assert!(panel.freeze(std::slice::from_ref(&wire), &live()).is_err());
    wire.background = [40, 80, 120];
    panel.rounds = 5;
    assert!(panel.load(&file, &[wire]).is_err());
    assert_eq!(panel.rounds, 5);
    assert_eq!(panel.entries.len(), 2);
    let mut bad: Value = serde_json::from_str(&text).unwrap();
    bad["items"][0]["target"] = json!("untrusted");
    std::fs::write(&file, bad.to_string()).unwrap();
    assert!(panel.load(&file, &[scene]).is_err());
}

#[test]
fn altered_list_route_or_device_needs_another_confirmation() {
    let mut panel = Panel {
        entries: vec![Entry::new(1)],
        ..Default::default()
    };
    let scenes = [sample()];
    let s = live();
    let review = panel.freeze(&scenes, &s).unwrap();
    assert_eq!(
        review.payload["playlist"]["items"][0]["captures"]["1"]["process"],
        789
    );
    let reject = |_: Value| -> bool { panic!("stale review was submitted") };
    for (key, value) in [
        ("version", json!(6)),
        ("pending", json!(true)),
        ("playlist", json!({"active":false,"event":{"revision":5}})),
        ("preload", json!({"ready":true})),
    ] {
        let mut changed = s.clone();
        changed["scene"][key] = value;
        panel.review = Some(review.clone());
        assert!(panel.submit(&scenes, &changed, reject).is_err());
    }
    let mut changed = scenes.clone();
    let Input::Capture {
        target: Some(Target::Window { process, .. }),
        ..
    } = &mut changed[0].layers[0].input
    else {
        panic!()
    };
    *process += 1;
    panel.review = Some(review.clone());
    assert!(panel.submit(&changed, &s, reject).is_err());
    panel.review = Some(review.clone());
    panel.rounds = 2;
    assert!(panel.submit(&scenes, &s, reject).is_err());
    panel.rounds = 1;
    panel.review = Some(review.clone());
    let mut other = s.clone();
    other["session_id"] = json!("another");
    assert!(panel.submit(&scenes, &other, reject).is_err());
    panel.review = Some(review);
    assert!(panel.submit(&scenes, &s, |_| true).is_ok());
    assert!(panel.submit(&scenes, &s, reject).is_err());
}

#[test]
fn transition_rehearsal_preserves_order_holds_and_confirmed_versions() {
    use orange_program::scene::transition::Effect;
    let deck = orange_program::scene::Deck::default();
    let dir = tempfile::tempdir().unwrap();
    let mut list = Panel::for_room(dir.path());
    list.entries = Effect::ALL
        .iter()
        .enumerate()
        .map(|(i, _)| Entry {
            cue: None,
            media_fade: None,
            id: 1 + i as u32 % 2,
            hold: Hold::Seconds {
                seconds: i as u32 + 2,
            },
            transition: Transition::default(),
        })
        .collect();
    list.rounds = 4;
    let originals = list.entries.clone();
    for (index, effect) in Effect::ALL.into_iter().enumerate() {
        let t = Transition {
            effect,
            duration_ms: if effect == Effect::Cut { 0 } else { 800 },
        };
        let expected = list.transitions();
        assert!(list.change_transition(index, &expected, t));
        assert_eq!(list.entries[index].hold, originals[index].hold);
        assert_eq!(list.entries[index].id, originals[index].id);
    }
    assert!(list.dirty());
    list.save_room(&deck.scenes).unwrap();
    let mut restored = Panel::for_room(dir.path());
    assert!(!restored.dirty());
    assert_eq!(restored.entries, list.entries);
    assert_eq!(restored.rounds, 4);
    let choices = restored.transitions();
    let review = restored.freeze(&deck.scenes, &live()).unwrap();
    for (i, effect) in Effect::ALL.into_iter().enumerate() {
        assert_eq!(
            review.payload["playlist"]["items"][i]["transition"]["effect"],
            json!(effect)
        );
    }
    restored.review = Some(review.clone());
    assert!(!restored.change_transition(2, &choices, Transition::default()));
    assert_eq!(restored.review, Some(review));
    restored.clear_review();
    assert!(!restored.change_transition(choices.len(), &choices, Transition::default()));
    restored.entries.swap(0, 1);
    assert!(!restored.change_transition(2, &choices, Transition::default()));
}

#[test]
fn operator_hold_is_versioned_and_cannot_authorize_an_automatic_shutdown() {
    let scenes = orange_program::scene::Deck::default().scenes;
    let mut p = Panel::default();
    p.slide_tour(&scenes).unwrap();
    p.entries[0].hold = Hold::Operator {};
    let snap = preset::Preset::snapshot(&p, &scenes).unwrap();
    assert_eq!(snap.minimum_room_reader(), "0.2.181");
    assert_eq!(snap.minimum_with_cards(), "0.2.181");
    let mut value = serde_json::to_value(&snap).unwrap();
    let parse = |v: &Value| preset::Preset::parse(&serde_json::to_vec(v).unwrap());
    assert_eq!(value["version"], 6);
    assert_eq!(parse(&value).unwrap(), snap);
    value["version"] = 5.into();
    assert!(parse(&value).is_err());
    value["version"] = 6.into();
    value["items"][0]["entry"]["hold"]["seconds"] = 2.into();
    assert!(parse(&value).is_err());
    let mut s = live();
    assert!(p.freeze(&scenes, &s).is_err());
    s["scene"]["playlist_operator"] = true.into();
    s["scene"]["playlist_finish"] = true.into();
    p.review = Some(p.freeze(&scenes, &s).unwrap());
    p.entries[0].hold = Hold::Seconds { seconds: 3 };
    assert_eq!(
        preset::Preset::snapshot(&p, &scenes)
            .unwrap()
            .minimum_room_reader(),
        "0.2.175"
    );
    assert!(
        p.submit(&scenes, &s, |_| panic!("edited list sent"))
            .is_err()
    );
    p.entries.last_mut().unwrap().hold = Hold::Operator {};
    p.end_after_last = true;
    assert!(p.finish_condition(&s).is_err());
}

#[test]
fn zoom_tour_checks_version_and_retains_only_the_necessary_reader() {
    let scenes = orange_program::scene::Deck::default().scenes;
    let mut p = Panel::default();
    assert!(p.zoom_tour(&scenes[..1]).is_err());
    p.zoom_tour(&scenes).unwrap();
    let snap = preset::Preset::snapshot(&p, &scenes).unwrap();
    assert!(p.zoom_tour(&scenes).is_err());
    assert!(p.review.is_none());
    assert_eq!(p.entries.len(), 5);
    assert!(p.entries[1..].iter().all(|e| e.transition.effect.is_zoom()));
    let bytes = include_bytes!("../../../../../assets/templates/ZoomTour.orange-playlist");
    let expected = preset::Preset::parse(bytes).unwrap();
    assert_eq!(expected, snap);
    assert_eq!(expected.minimum_room_reader(), "0.2.183");
    assert_eq!(expected.minimum_with_cards(), "0.2.183");
    let mut wire = serde_json::to_value(snap).unwrap();
    assert_eq!(wire["version"], 7);
    for v in [1, 2, 3, 4, 5, 6, 8] {
        wire["version"] = v.into();
        assert!(preset::Preset::parse(&serde_json::to_vec(&wire).unwrap()).is_err());
    }
    wire["version"] = 7.into();
    wire["items"][1]["entry"]["transition"]["effect"] = "grow_unknown".into();
    assert!(preset::Preset::parse(&serde_json::to_vec(&wire).unwrap()).is_err());
    p.entries[0].hold = Hold::Operator {};
    let minimum = |panel: &Panel| {
        preset::Preset::snapshot(panel, &scenes)
            .unwrap()
            .minimum_room_reader()
    };
    assert_eq!(minimum(&p), "0.2.183");
    for item in &mut p.entries[1..] {
        item.transition = Transition::default();
    }
    assert_eq!(minimum(&p), "0.2.181");
}

#[test]
fn slide_tour_is_versioned_without_upgrading_earlier_presets() {
    use orange_program::scene::{Deck, transition::Effect};
    let deck = Deck::default();
    let bytes = include_bytes!("../../../../../assets/templates/SlideTour.orange-playlist");
    let p = preset::Preset::parse(bytes).unwrap();
    assert_eq!(p.minimum_room_reader(), "0.2.175");
    assert_eq!(p.minimum_with_cards(), "0.2.175");
    p.check(&deck.scenes).unwrap();
    let mut fresh = Panel::default();
    assert!(fresh.slide_tour(&deck.scenes[..1]).is_err());
    fresh.slide_tour(&deck.scenes).unwrap();
    assert_eq!(fresh.entries.len(), 9);
    assert_eq!(fresh.rounds, 1);
    assert!(fresh.review.is_none());
    assert_eq!(fresh.entries[0].transition, Transition::default());
    let unique = fresh
        .entries
        .iter()
        .skip(1)
        .map(|e| e.transition.effect.label())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(unique.len(), 8);
    assert!(
        fresh.entries[1..]
            .iter()
            .all(|e| e.transition.effect.is_slide() && e.transition.duration_ms == 800)
    );
    let snap = preset::Preset::snapshot(&fresh, &deck.scenes).unwrap();
    assert_eq!(p, snap);
    assert!(fresh.slide_tour(&deck.scenes).is_err());
    assert_eq!(p, preset::Preset::snapshot(&fresh, &deck.scenes).unwrap());
    let mut wire: Value = serde_json::from_slice(bytes).unwrap();
    for version in [1, 2, 3, 4, 6] {
        wire["version"] = version.into();
        assert!(preset::Preset::parse(&serde_json::to_vec(&wire).unwrap()).is_err());
    }
    wire["version"] = 5.into();
    wire["items"][1]["entry"]["transition"]["effect"] = "slide_unknown".into();
    assert!(preset::Preset::parse(&serde_json::to_vec(&wire).unwrap()).is_err());
    fresh.entries[1].transition.effect = Effect::FadeColor([2, 33, 210]);
    let mixed = preset::Preset::snapshot(&fresh, &deck.scenes).unwrap();
    assert_eq!(mixed.minimum_room_reader(), "0.2.175");
    fresh.entries.truncate(2);
    let earlier = preset::Preset::snapshot(&fresh, &deck.scenes).unwrap();
    assert_eq!(earlier.minimum_room_reader(), "0.2.168");
}

#[test]
fn color_tour_uses_local_scene_ids_only_in_an_empty_draft() {
    let mut list = Panel::default();
    let scenes = [
        Scene::new(93, "first".into()),
        Scene::new(71, "second".into()),
    ];
    assert!(list.color_tour(&scenes[..1]).is_err());
    assert!(list.entries.is_empty());
    list.color_tour(&scenes).unwrap();
    assert_eq!(list.rounds, 1);
    assert_eq!(
        list.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
        [71, 93, 71, 93, 71]
    );
    assert!(
        list.entries
            .iter()
            .all(|e| e.media_fade.is_none() && e.cue.is_none())
    );
    let saved = list.entries.clone();
    assert!(list.color_tour(&scenes).is_err());
    assert_eq!(list.entries, saved);
    assert_eq!(
        preset::Preset::snapshot(&list, &scenes)
            .unwrap()
            .minimum_room_reader(),
        "0.2.168"
    );
}

#[test]
fn color_tour_keeps_both_colors_and_requires_the_matching_reader() {
    use orange_program::scene::{
        Deck,
        transition::{Effect, Palette},
    };
    let bytes = include_bytes!("../../../../../assets/templates/ColorTour.orange-playlist");
    let deck = Deck::default();
    let list = preset::Preset::parse(bytes).unwrap();
    list.check(&deck.scenes).unwrap();
    assert_eq!(list.minimum_room_reader(), "0.2.168");
    assert_eq!(list.minimum_with_cards(), "0.2.168");
    let mut panel = Panel::default();
    list.apply(&mut panel);
    let ocean = Palette {
        main: [16, 50, 85],
        accent: [48, 224, 199],
    };
    assert_eq!(
        panel
            .entries
            .iter()
            .map(|e| e.transition.effect)
            .collect::<Vec<_>>(),
        [
            Effect::Cut,
            Effect::FadeColor(ocean.main),
            Effect::SweepRight(Palette::ORANGE),
            Effect::SweepLeft(ocean),
            Effect::DiamondOpen(Palette {
                main: [155, 30, 86],
                accent: [255, 179, 192]
            })
        ]
    );
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("tour.orange-playlist");
    list.write(&file, false).unwrap();
    assert_eq!(
        list,
        preset::Preset::parse(&std::fs::read(&file).unwrap()).unwrap()
    );
    for version in [1, 2, 3, 5] {
        let mut value: Value = serde_json::from_slice(bytes).unwrap();
        value["version"] = version.into();
        assert!(preset::Preset::parse(&serde_json::to_vec(&value).unwrap()).is_err());
    }
    let mut invalid: Value = serde_json::from_slice(bytes).unwrap();
    invalid["items"][3]["entry"]["transition"]["effect"]["sweep_left"]["accent"] = json!([1, 2]);
    std::fs::write(&file, serde_json::to_vec(&invalid).unwrap()).unwrap();
    assert!(panel.load(&file, &deck.scenes).is_err());
    assert_eq!(
        list,
        preset::Preset::snapshot(&panel, &deck.scenes).unwrap()
    );
}

#[test]
fn shipped_transition_tour_loads_on_a_fresh_deck_without_devices() {
    use orange_program::scene::{Deck, transition::Effect};
    let deck = Deck::default();
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/templates/TransitionTour.orange-playlist");
    let mut list = Panel::default();
    list.load(&file, &deck.scenes).unwrap();
    assert_eq!(list.rounds, 1);
    assert_eq!(list.entries.len(), 16);
    for (i, (entry, effect)) in list.entries.iter().zip(Effect::ALL).enumerate() {
        assert_eq!(entry.id, 2 - i as u32 % 2);
        assert_eq!(entry.transition.effect, effect);
        assert_eq!(entry.hold, Hold::Seconds { seconds: 2 });
        assert_eq!(
            entry.transition.duration_ms,
            if effect == Effect::Cut { 0 } else { 800 }
        );
    }
    assert!(list.review.is_none());
    assert!(list.freeze(&deck.scenes, &live()).is_ok());
    let mut custom = deck.scenes.clone();
    custom[0].background = [210, 122, 23];
    assert!(list.load(&file, &custom).is_err());
    assert_eq!(list.entries.len(), 16);
}

fn linked() -> (
    Panel,
    Vec<Scene>,
    Vec<orange_program::scene::card::Spec>,
    Value,
) {
    let scenes = orange_program::scene::Deck::default().scenes;
    let cards: Vec<_> = ["private-alpha", "private-beta", "unused-private"]
        .map(|text| orange_program::scene::card::Spec {
            text: text.into(),
            seconds: 8,
            ..Default::default()
        })
        .into();
    let mut panel = Panel::default();
    panel.sync_cards(&cards);
    for i in [0, 1, 0] {
        let mut e = Entry::new(scenes[i].id);
        e.cue = Some(cue::Link {
            digest: cue::digest(&cards[i]),
            delay_seconds: 1,
        });
        panel.entries.push(e);
    }
    let mut state = live();
    state["card"] = json!({"revision":0});
    state["scene"]["card_sync"] = json!({"version":1,"epoch":7,"revision":1});
    (panel, scenes, cards, state)
}

#[test]
fn changing_only_a_ticker_direction_breaks_the_scene_link() {
    use orange_program::scene::ticker::Direction;
    let (mut p, scenes, mut cards, mut s) = linked();
    cards[1].scroll = Some(Direction::Right);
    p.sync_cards(&cards);
    assert!(p.freeze(&scenes, &s).is_err());
    p.entries[1].cue.as_mut().unwrap().digest = cue::digest(&cards[1]);
    assert!(p.freeze(&scenes, &s).is_err());
    s["card"]["deck_tickers"] = true.into();
    let review = p.freeze(&scenes, &s).unwrap();
    assert_eq!(review.payload["playlist"]["cards"][1]["scroll"], "right");
    p.review = Some(review);
    p.text_confirmed = true;
    cards[1].scroll = Some(Direction::Left);
    p.sync_cards(&cards);
    assert!(p.submit(&scenes, &s, |_| panic!("changed ticker")).is_err());
}

#[test]
fn linked_cards_require_consent_and_only_approved_used_text_reaches_the_worker() {
    let (mut p, scenes, mut cards, s) = linked();
    let review = p.freeze(&scenes, &s).unwrap();
    assert_eq!(review.payload["playlist"]["cards"], json!(&cards[..2]));
    assert!(!review.payload.to_string().contains("unused-private"));
    assert_eq!(review.payload["playlist"]["items"][2]["cue"]["card"], 1);
    assert_eq!(review.payload["playlist"]["card_epoch"], 7);
    p.review = Some(review.clone());
    assert!(p.submit(&scenes, &s, |_| panic!("no consent")).is_err());
    p.text_confirmed = true;
    let mut stale = s.clone();
    stale["scene"]["card_sync"]["epoch"] = 8.into();
    assert!(
        p.submit(&scenes, &stale, |_| panic!("controller changed"))
            .is_err()
    );
    cards.reverse();
    p.sync_cards(&cards);
    assert_eq!(p.freeze(&scenes, &s).unwrap(), review);
    p.review = Some(review.clone());
    p.text_confirmed = true;
    cards[2].seconds = 7;
    p.sync_cards(&cards);
    assert!(p.submit(&scenes, &s, |_| panic!("replaced text")).is_err());
    assert!(p.freeze(&scenes, &s).is_err());
    p.entries[0].cue = None;
    p.entries[2].cue = None;
    p.review = Some(p.freeze(&scenes, &s).unwrap());
    p.text_confirmed = true;
    assert!(
        p.submit(&scenes, &s, |v| v["playlist"]["cards"]
            .as_array()
            .unwrap()
            .len()
            == 1)
            .is_ok()
    );
}

#[test]
fn playlist_fade_coexists_with_card_references_and_keeps_approval_local() {
    let (mut p, scenes, cards, mut s) = linked();
    p.entries[0].media_fade = Some(orange_program::mix::media_fade::Spec {
        fade_ms: 1400,
        targets: orange_program::mix::media_fade::Targets {
            monitor: Some(50),
            ..Default::default()
        },
    });
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("combined.orange-playlist");
    p.save(&file, &scenes).unwrap();
    let value = std::fs::read_to_string(&file).unwrap();
    assert!(!value.contains("private-"));
    assert_eq!(serde_json::from_str::<Value>(&value).unwrap()["version"], 3);
    let mut copy = Panel::default();
    copy.load(&file, &scenes).unwrap();
    assert_eq!(copy.entries, p.entries);
    s["scene"]["playlist_fade_version"] = 1.into();
    s["media_fade"] = json!(orange_program::mix::media_fade::Controller::default().snapshot());
    assert!(copy.freeze(&scenes, &s).is_err());
    copy.sync_cards(&cards);
    copy.review = Some(copy.freeze(&scenes, &s).unwrap());
    assert!(
        copy.submit(&scenes, &s, |_| panic!("missing consent"))
            .is_err()
    );
    copy.text_confirmed = true;
    copy.submit(&scenes, &s, |v| {
        assert_eq!(
            v["playlist"]["items"][0]["media_fade"]["targets"]["monitor"],
            50
        );
        assert_eq!(v["playlist"]["cards"].as_array().unwrap().len(), 2);
        true
    })
    .unwrap();
}

#[test]
fn portable_settings_carry_no_text_and_linked_lists_reject_an_old_worker() {
    let (mut p, scenes, cards, s) = linked();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cards.orange-playlist");
    p.save(&path, &scenes).unwrap();
    let value = std::fs::read_to_string(&path).unwrap();
    assert!(!value.contains("private-"));
    let mut v: Value = serde_json::from_str(&value).unwrap();
    assert_eq!(v["version"], 2);
    let mut other = Panel::default();
    other.load(&path, &scenes).unwrap();
    assert!(other.freeze(&scenes, &s).is_err());
    other.sync_cards(&cards);
    assert!(other.freeze(&scenes, &s).is_ok());
    assert!(other.freeze(&scenes, &live()).is_err());
    p.entries[0].cue.as_mut().unwrap().delay_seconds = 10;
    assert!(p.freeze(&scenes, &s).is_err());
    for (field, bad) in [
        ("/version", json!(1)),
        ("/items/0/entry/cue/digest", json!("A".repeat(64))),
        ("/items/0/entry/cue/delay_seconds", json!(3601)),
    ] {
        let old = v.pointer(field).unwrap().clone();
        *v.pointer_mut(field).unwrap() = bad;
        std::fs::write(&path, v.to_string()).unwrap();
        assert!(other.load(&path, &scenes).is_err());
        *v.pointer_mut(field).unwrap() = old;
    }
}

#[test]
fn narration_needs_separate_permission_and_never_follows_a_saved_list() {
    let (mut p, scenes, _, mut s) = linked();
    s["card"]["narrator"] = json!("system");
    p.review = Some(p.freeze(&scenes, &s).unwrap());
    p.text_confirmed = true;
    p.speech.selected[0] = true;
    assert!(
        p.submit(&scenes, &s, |_| panic!("unapproved voice"))
            .is_err()
    );
    p.review = Some(p.freeze(&scenes, &s).unwrap());
    p.text_confirmed = true;
    p.speech.selected[0] = true;
    p.speech.selected[2] = true;
    p.speech.confirmed = true;
    let path = tempfile::tempdir().unwrap();
    let file = path.path().join("visual.orange-playlist");
    p.save(&file, &scenes).unwrap();
    let raw = std::fs::read_to_string(&file).unwrap();
    assert!(!raw.contains("narration") && !raw.contains("speech") && !raw.contains("private"));
    p.submit(&scenes, &s, |cmd| {
        assert_eq!(
            cmd["playlist"]["narration"],
            json!({"items":[1,3],"host_revision":null})
        );
        true
    })
    .unwrap();
    assert!(!p.speech.confirmed && !p.speech.selected.contains(&true));
    p.load(&file, &scenes).unwrap();
    p.review = Some(p.freeze(&scenes, &s).unwrap());
    p.text_confirmed = true;
    p.submit(&scenes, &s, |cmd| {
        cmd["playlist"].get("narration").is_none()
    })
    .unwrap();

    p.review = Some(p.freeze(&scenes, &s).unwrap());
    p.speech.selected[1] = true;
    p.speech.confirmed = true;
    p.text_confirmed = true;
    s["card"]["narrator"] = Value::Null;
    assert!(
        p.submit(&scenes, &s, |_| panic!("changed speaker"))
            .is_err()
    );
    p.clear_review();
    assert!(!p.speech.selected.contains(&true));
}

#[test]
fn visible_host_and_an_unchanged_handoff_are_required_for_presenter_readings() {
    let (mut p, mut scenes, _, mut s) = linked();
    let asset = "f".repeat(64);
    s["host"] = json!({"digest":asset});
    s["card"]["narrator"] = "host".into();
    s["handoff"] = json!({"pending":false,"human":false,"revision":4});
    scenes[0]
        .add(orange_program::scene::Input::Avatar { digest: asset })
        .unwrap();
    for index in [1, 0, 2] {
        p.review = Some(p.freeze(&scenes, &s).unwrap());
        p.speech.selected[index] = true;
        p.speech.confirmed = true;
        p.text_confirmed = true;
        if index == 2 {
            s["handoff"]["revision"] = 5.into();
        }
        let result = p.submit(&scenes, &s, |cmd| {
            assert_eq!(index, 0);
            assert_eq!(
                cmd["playlist"]["narration"],
                json!({"items":[1],"host_revision":4})
            );
            true
        });
        assert_eq!(result.is_ok(), index == 0);
        p.clear_review();
    }
}

#[test]
fn playlist_fade_preset_roundtrips_without_live_permissions_and_invalidates_stale_review() {
    use orange_program::{
        mix::media_fade::{Controller, Spec, Targets},
        scene::Deck,
    };
    let dir = tempfile::tempdir().unwrap();
    let deck = Deck::default();
    let mut p = Panel::for_room(dir.path());
    p.entries = vec![Entry::new(1), Entry::new(2)];
    let mut state = live();
    assert!(
        p.freeze(&deck.scenes, &state).unwrap().payload["playlist"]
            .get("fade_revision")
            .is_none()
    );
    let mut spec = Spec {
        fade_ms: 450,
        targets: Targets::default(),
    };
    p.entries[1].media_fade = Some(spec);
    assert!(preset::Preset::snapshot(&p, &deck.scenes).is_err());
    spec.targets.stream = Some(40);
    p.entries[1].media_fade = Some(spec);
    assert!(p.freeze(&deck.scenes, &state).is_err());
    state["scene"]["playlist_fade_version"] = 1.into();
    state["media_fade"] = json!(Controller::default().snapshot());
    let first = p.freeze(&deck.scenes, &state).unwrap();
    assert_eq!(first.payload["playlist"]["fade_revision"], 0);
    assert_eq!(
        first.payload["playlist"]["items"][1]["media_fade"],
        json!(spec)
    );
    assert!(
        first.payload["playlist"]["items"][0]
            .get("media_fade")
            .is_none()
    );
    p.review = Some(first);
    state["media_fade"]["revision"] = 1.into();
    assert!(
        p.submit(&deck.scenes, &state, |_| panic!("stale launch"))
            .is_err()
    );
    state["media_fade"]["pending"] = true.into();
    assert!(p.freeze(&deck.scenes, &state).is_err());
    let preset = preset::Preset::snapshot(&p, &deck.scenes).unwrap();
    assert_eq!(preset.minimum_room_reader(), "0.2.152");
    p.save_room(&deck.scenes).unwrap();
    let fresh = Panel::for_room(dir.path());
    assert_eq!(fresh.entries, p.entries);
    let wire = json!(preset);
    assert_eq!(wire["version"], 3);
    assert!(!wire.to_string().contains("fade_revision"));
    for (key, value) in [
        ("/version", json!(1)),
        ("/items/1/entry/media_fade/fade_ms", json!(10001)),
        ("/items/1/entry/media_fade/targets/stream", json!(120)),
    ] {
        let mut bad = wire.clone();
        *bad.pointer_mut(key).unwrap() = value;
        let decoded: preset::Preset = serde_json::from_value(bad).unwrap();
        assert!(decoded.check(&deck.scenes).is_err());
    }
}

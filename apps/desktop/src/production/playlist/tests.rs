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

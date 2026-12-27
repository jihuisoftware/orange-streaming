use super::*;

fn scene() -> Scene {
    let mut s = Scene::new(1, "Live".into());
    s.add(Input::Text {
        text: "original-title".into(),
        size: 48,
        rgb: [255; 3],
    })
    .unwrap();
    s.add(Input::Solid { rgb: [88; 3] }).unwrap();
    s.layers[1].landscape.opacity = 0;
    s.layers[1].portrait.opacity = 0;
    s
}

fn edit(revision: u64, action: Action) -> Edit {
    Edit {
        target: Target {
            layer: 1,
            gate: 5,
            version: 0,
            revision,
        },
        action,
        text: (action == Action::Replace).then(|| "temporary-title".into()),
    }
}

#[test]
fn live_text_admission_checks_layer_and_strict_input_without_revealing_copy() {
    let mut scene = scene();
    scene.layers[0].locked = true;
    let s = Switcher::default();
    s.published(&scene, 0);
    assert_eq!(s.status()["texts"]["items"], json!([]));
    assert!(s.prepare_text(edit(0, Action::Hide)).is_err());
    scene.layers[0].locked = false;
    scene.layers[0].portrait.visible = false;
    let s = Switcher::default();
    s.published(&scene, 0);
    assert_eq!(s.status()["texts"]["items"][0]["portrait"], false);
    assert!(!s.status().to_string().contains("original-title"));
    for copy in [
        "".to_string(),
        " \n ".into(),
        "a\nb\nc\nd\ne".into(),
        "embedded\r".into(),
        "播".repeat(121),
    ] {
        let mut e = edit(0, Action::Replace);
        e.text = Some(copy);
        assert!(s.prepare_text(e).is_err());
    }
    let mut e = edit(0, Action::Hide);
    e.text = Some("unexpected".into());
    assert!(s.prepare_text(e).is_err());
    for (layer, revision, version) in [(0, 0, 0), (2, 0, 0), (1, 1, 0), (1, 0, 1)] {
        let mut e = edit(revision, Action::Hide);
        e.target.layer = layer;
        e.target.version = version;
        assert!(s.prepare_text(e).is_err());
    }
    assert_eq!(s.status()["texts"]["revision"], 0);
    assert!(serde_json::from_value::<Event>(json!({"version":0,"layer":1,"revision":1,"sample_48k":100,"action":"replace","applied":true,"text":"reject"})).is_err());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn live_text_cancels_on_standby_or_take_and_rechecks_queued_work() {
    use orange_program::scene::transition::Transition;
    let scene = scene();
    let s = Switcher::default();
    s.published(&scene, 0);
    let mut p = Prepared::new(scene.clone(), Some(&s)).unwrap();
    let first = s.prepare_text(edit(0, Action::Replace)).unwrap();
    let late = s.prepare_text(edit(0, Action::Hide)).unwrap();
    assert_eq!(s.enqueue_text(first), Ok(1));
    assert!(s.enqueue_text(late).is_err());
    assert!(!s.status().to_string().contains("temporary-title"));
    let next = Scene::new(2, "Next".into());
    assert!(s.request(0, next.clone(), Transition::default()).is_err());
    s.commit_text(&mut p, 1920, None);
    assert_eq!(s.status()["texts"]["last"]["applied"], false);
    assert_eq!(s.status()["texts"]["items"][0]["custom"], false);
    let stale = s.prepare_text(edit(1, Action::Replace)).unwrap();
    assert_eq!(s.request(0, next.clone(), Transition::default()), Ok(1));
    assert!(s.enqueue_text(stale).is_err());
    assert!(s.begin_frame(3840).is_some());
    assert!(s.prepare_text(edit(1, Action::Hide)).is_err());
    s.published(&next, 3840);
    assert_eq!(s.status()["texts"]["revision"], 0);
    assert_eq!(s.status()["texts"]["items"], json!([]));
}

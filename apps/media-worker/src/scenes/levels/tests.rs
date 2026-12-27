use super::*;
use crate::scenes::{Input, Transition};
use orange_program::scene::Rect;

fn setup() -> (Switcher, Prepared) {
    let mut s = Scene::new(2, "private-scene-name".into());
    for rgb in [[200, 0, 0], [0, 200, 0], [0, 0, 200]] {
        s.add(Input::Solid { rgb }).unwrap();
    }
    s.layers[0].portrait.visible = false;
    s.layers[0].landscape.opacity = 50;
    s.layers[1].portrait.bounds = Rect {
        x: 50,
        y: 50,
        w: 850,
        h: 750,
    };
    s.layers[2].locked = true;
    let switcher = Switcher {
        canvases: CANVASES.to_vec(),
        ..Default::default()
    };
    let mut ready = Prepared::new(s.clone(), Some(&switcher)).unwrap();
    ready.motion_origin = Some(48000);
    switcher.published(&s, 48000);
    switcher.advance_auto(72000, Some(3), 0);
    (switcher, ready)
}
fn command() -> Edit {
    Edit {
        version: 0,
        revision: 0,
        gate: 3,
        fade_ms: 400,
        changes: vec![
            Change {
                layer: 1,
                landscape: Some(0),
                portrait: None,
            },
            Change {
                layer: 2,
                landscape: None,
                portrait: Some(50),
            },
        ],
    }
}
fn status(s: &Switcher) -> Status {
    let raw = s.status()["layer_mix"].clone();
    assert!(!raw.to_string().contains("private-scene-name"));
    serde_json::from_value(raw).unwrap()
}
#[test]
fn layer_mix_validates_the_whole_set_and_never_reveals_disabled_sources() {
    let (mut s, _) = setup();
    let initial = status(&s);
    assert_eq!(initial.rows.len(), 2);
    assert!(initial.rows[1].portrait.is_none());
    for (id, wide, tall) in [
        (3, None, Some(0)),
        (1, None, Some(50)),
        (4, Some(1), None),
        (2, Some(100), None),
        (2, Some(101), None),
        (2, None, None),
    ] {
        let mut cmd = command();
        cmd.changes[1] = Change {
            layer: id,
            landscape: wide,
            portrait: tall,
        };
        assert!(s.edit_layers(cmd, 3).is_err());
        assert_eq!(status(&s), initial);
    }
    let mut hidden = command();
    hidden.changes.truncate(1);
    hidden.changes[0].portrait = Some(50);
    assert!(s.edit_layers(hidden, 3).is_err());
    s.canvases = vec![Canvas::Landscape];
    assert!(s.edit_layers(command(), 3).is_err());
    s.canvases = CANVASES.to_vec();
    s.clean_only = Some(Canvas::Portrait);
    s.state.lock().unwrap().active.as_mut().unwrap().0.layers[1].overlay = true;
    assert!(s.edit_layers(command(), 3).is_err());
    assert!(status(&s).rows[0].portrait.is_none());
}

#[test]
fn layer_mix_checks_revision_standby_at_commit_and_resets_on_a_new_take() {
    let (s, mut current) = setup();
    let cmd = command();
    assert!(s.edit_layers(cmd.clone(), 4).is_err());
    assert_eq!(s.edit_layers(cmd.clone(), 3), Ok(1));
    assert!(status(&s).pending);
    assert!(s.edit_layers(cmd.clone(), 3).is_err());
    let next = Scene::new(3, "Other".into());
    assert!(s.request(0, next.clone(), Transition::default()).is_err());
    s.commit_layers(&mut current, 73920, None);
    let cancelled = status(&s);
    assert!(!cancelled.last.unwrap().applied);
    assert!(cancelled.previous.is_empty());
    assert!(s.edit_layers(cmd.clone(), 3).is_err());
    s.edit_layers(
        Edit {
            gate: 5,
            revision: 1,
            ..cmd.clone()
        },
        5,
    )
    .unwrap();
    s.advance_auto(96000, Some(5), 0);
    s.commit_layers(&mut current, 96000, Some(5));
    s.advance_auto(105600, Some(5), 0);
    let half = status(&s);
    assert_eq!(half.rows[1].landscape.unwrap().current, 5000);
    assert_eq!(half.rows[0].portrait.unwrap().current, 7500);
    assert_eq!(half.rows[0].landscape.unwrap().current, 10000);
    assert_eq!(half.previous[0].landscape, Some(100));
    assert_eq!(half.previous[1].portrait, Some(100));
    assert_eq!(
        current.scene,
        s.state.lock().unwrap().active.as_ref().unwrap().0
    );
    assert_eq!(s.request(0, next.clone(), Transition::default()), Ok(1));
    assert!(s.begin_frame(107520).is_some());
    assert!(
        s.edit_layers(
            Edit {
                revision: 2,
                ..cmd.clone()
            },
            3
        )
        .is_err()
    );
    assert_eq!(s.published(&next, 107520), Some(1));
    assert_eq!(status(&s), Status::default());
    assert!(s.edit_layers(cmd, 3).is_err());
}

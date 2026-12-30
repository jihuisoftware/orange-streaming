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

#[test]
fn linked_placement_validates_both_banks_and_never_consumes_half_a_revision() {
    use orange_program::scene::live_layers::placement::{self, Goal};
    let (s, mut current) = setup();
    let mut edit = placement::Edit {
        version: 0,
        gate: 3,
        revision: 0,
        mix_revision: 0,
        duration_ms: 400,
        changes: vec![placement::Change {
            layer: 1,
            canvas: Canvas::Landscape,
            goal: Goal::Fixed {
                bounds: Rect {
                    x: 400,
                    y: 0,
                    w: 600,
                    h: 1000,
                },
            },
        }],
        levels: command().changes,
    };
    assert_eq!(s.status()["placement_levels"]["version"], 1);
    assert!(s.snapshot(false)["placement_levels"].is_null());
    for change in [
        Change {
            layer: 3,
            landscape: Some(0),
            portrait: None,
        },
        Change {
            layer: 2,
            landscape: Some(101),
            portrait: None,
        },
        Change {
            layer: 1,
            landscape: None,
            portrait: Some(20),
        },
        Change {
            layer: 2,
            landscape: None,
            portrait: Some(100),
        },
        Change {
            layer: 0,
            landscape: None,
            portrait: Some(70),
        },
    ] {
        let mut bad = edit.clone();
        bad.levels[1] = change;
        assert!(s.place_layers(bad, 3).is_err());
        assert_eq!(s.status()["placement"]["revision"], 0);
        assert_eq!(status(&s).revision, 0);
    }
    let mut duplicate = edit.clone();
    duplicate.levels.push(duplicate.levels[0]);
    assert!(s.place_layers(duplicate, 3).is_err());
    edit.revision = u64::MAX;
    assert!(s.place_layers(edit.clone(), 3).is_err());
    assert_eq!(status(&s).revision, 0);
    edit.revision = 0;
    s.state.lock().unwrap().levels.revision = u64::MAX;
    edit.mix_revision = u64::MAX;
    assert!(s.place_layers(edit.clone(), 3).is_err());
    assert_eq!(s.status()["placement"]["revision"], 0);
    s.state.lock().unwrap().levels.revision = 0;
    edit.mix_revision = 0;
    s.place_layers(edit.clone(), 3).unwrap();
    assert_eq!(status(&s).revision, 1);
    assert!(status(&s).pending && s.edit_layers(command(), 3).is_err());
    let initial = current.scene.clone();
    s.commit_layers(&mut current, 73920, None);
    let cancelled = status(&s);
    assert!(!cancelled.last.unwrap().applied);
    assert!(cancelled.previous.is_empty());
    assert_eq!(s.status()["placement"]["last"]["applied"], false);
    assert!(
        !s.status()["placement_levels"]["undo_levels"]
            .as_bool()
            .unwrap()
    );
    assert_eq!(current.scene, initial);
    assert!(s.place_layers(edit.clone(), 3).is_err());
    edit.revision = 1;
    edit.mix_revision = 1;
    assert_eq!(s.place_layers(edit, 3), Ok(2));
    s.commit_layers(&mut current, 96000, Some(3));
    s.advance_auto(105600, Some(3), 0);
    let v = s.status();
    let read = status(&s);
    assert_eq!(v["placement_levels"]["undo_levels"], true);
    assert_eq!(v["placement"]["last"]["sample_48k"], 96000);
    assert_eq!(read.last.unwrap().sample_48k, 96000);
    assert_eq!(read.rows[1].landscape.unwrap().current, 5000);
    assert_eq!(read.rows[0].portrait.unwrap().current, 7500);
    assert_eq!(read.previous[1].portrait, Some(100));
    let view = serde_json::from_value::<placement::Status>(v["placement"].clone()).unwrap();
    let left = view.views.iter().find(|v| v.layer == 1).unwrap();
    assert_eq!(left.current.x, 200);
    assert_eq!(left.remaining_ms, 200);
    // A rejected independent edit cannot detach the paired undo.
    assert!(s.edit_layers(command(), 3).is_err());
    assert_eq!(s.status()["placement_levels"]["undo_levels"], true);
    let mut independent = command();
    independent.revision = 2;
    independent.changes.truncate(1);
    independent.changes[0].landscape = Some(20);
    s.edit_layers(independent, 3).unwrap();
    s.commit_layers(&mut current, 105600, Some(3));
    assert_eq!(s.status()["placement_levels"]["undo_levels"], false);
    assert_eq!(status(&s).rows[1].landscape.unwrap().current, 5000);
    assert_eq!(current.scene, initial);
}

#[test]
fn live_placement_is_atomic_scoped_and_reversible_per_canvas() {
    use orange_program::scene::live_layers::placement::{self, Goal};
    let (mut s, mut current) = setup();
    let base = current.scene.clone();
    let change = placement::Change {
        layer: 1,
        canvas: Canvas::Landscape,
        goal: Goal::Fixed {
            bounds: Rect {
                x: 500,
                y: 500,
                w: 500,
                h: 500,
            },
        },
    };
    let tall = placement::Change {
        layer: 2,
        canvas: Canvas::Portrait,
        ..change
    };
    let mut edit = placement::Edit {
        version: 0,
        revision: 0,
        gate: 3,
        mix_revision: 0,
        levels: vec![],
        duration_ms: 400,
        changes: vec![change, tall],
    };
    let read = |s: &Switcher| {
        serde_json::from_value::<placement::Status>(s.status()["placement"].clone()).unwrap()
    };
    assert_eq!(read(&s).views.len(), 3);
    assert!(s.snapshot(false)["placement"].is_null());
    for id in [1, 3, 99] {
        edit.changes[1].layer = id;
        assert!(s.place_layers(edit.clone(), 3).is_err());
        assert_eq!(read(&s).revision, 0);
    }
    edit.changes[1] = tall;
    s.clean_only = Some(Canvas::Portrait);
    s.state.lock().unwrap().active.as_mut().unwrap().0.layers[1].overlay = true;
    assert!(s.place_layers(edit.clone(), 3).is_err());
    s.state.lock().unwrap().active.as_mut().unwrap().0.layers[1].overlay = false;
    s.clean_only = None;
    assert!(s.place_layers(edit.clone(), 4).is_err());
    assert_eq!(s.place_layers(edit.clone(), 3), Ok(1));
    assert!(s.edit_layers(command(), 3).is_err());
    assert!(
        s.request(0, Scene::new(3, "Other".into()), Transition::default())
            .is_err()
    );
    s.commit_layers(&mut current, 73920, None);
    let cancelled = read(&s);
    assert!(!cancelled.last.unwrap().applied && cancelled.previous.is_empty());
    assert!(s.place_layers(edit.clone(), 3).is_err());
    edit.revision = 1;
    s.edit_layers(command(), 3).unwrap();
    s.commit_layers(&mut current, 76000, Some(3));
    assert!(s.place_layers(edit.clone(), 3).is_err());
    edit.mix_revision = 1;
    assert_eq!(s.place_layers(edit.clone(), 3), Ok(2));
    s.commit_layers(&mut current, 96000, Some(3));
    s.advance_auto(105600, Some(3), 0);
    let half = read(&s);
    assert_eq!(half.previous.len(), 2);
    assert!(half.previous.iter().all(|c| c.goal == Goal::Authored {}));
    let wide = half.views.iter().find(|v| v.layer == 1).unwrap();
    assert_eq!(
        wide.current,
        Rect {
            x: 250,
            y: 250,
            w: 750,
            h: 750
        }
    );
    assert_eq!(wide.remaining_ms, 200);
    edit.revision = 2;
    edit.changes = half.previous;
    s.place_layers(edit.clone(), 3).unwrap();
    s.commit_layers(&mut current, 105600, Some(3));
    assert_eq!(
        read(&s)
            .views
            .iter()
            .find(|v| v.layer == 1)
            .unwrap()
            .current,
        wide.current
    );
    assert_eq!(current.scene, base);
    let other = Scene::new(3, "Other".into());
    s.request(0, other.clone(), Transition::default()).unwrap();
    assert!(s.begin_frame(107520).is_some());
    s.published(&other, 107520);
    assert_eq!(read(&s), placement::Status::default());
    assert!(s.place_layers(edit, 3).is_err());
}

use super::*;

fn fixture() -> (Status, SceneControl, Edit) {
    let edit = Edit {
        scene_revision: 4,
        revision: 3,
        target: 20,
        fade_ms: 600,
    };
    let control = SceneControl {
        revision: 4,
        backup: false,
        custom_backup: false,
        pending: false,
        sample_48k: Some(1000),
        elapsed_ms: Some(10),
        blocked_by: None,
        receipt: None,
    };
    let reading = Reading {
        scene_revision: 4,
        revision: 3,
        through_48k: 1920,
        current: FULL,
        target: FULL,
        remaining_ms: 0,
        pending: false,
        last: None,
    };
    (
        Status {
            reading,
            fresh: true,
            pending: false,
        },
        control,
        edit,
    )
}

#[test]
fn team_media_return_requires_current_settled_standby_and_an_explicit_target() {
    let (s, primary, e) = fixture();
    let c = SceneControl {
        backup: true,
        ..primary
    };
    assert!(!s.allows_return(primary, e));
    assert!(s.allows_return(c, e));
    assert!(s.allows_return(c, Edit { target: 100, ..e }));
    assert!(s.allows_return(
        c,
        Edit {
            target: 0,
            fade_ms: 0,
            ..e
        }
    ));
    for bad in [
        Edit { target: 0, ..e },
        Edit { target: 101, ..e },
        Edit {
            fade_ms: 10001,
            ..e
        },
        Edit { revision: 2, ..e },
        Edit {
            scene_revision: 3,
            ..e
        },
    ] {
        assert!(!s.allows_return(c, bad));
    }
    assert!(!Status { fresh: false, ..s }.allows_return(c, e));
    assert!(!Status { pending: true, ..s }.allows_return(c, e));
    assert!(
        !Status {
            reading: Reading {
                remaining_ms: 10,
                ..s.reading
            },
            ..s
        }
        .allows_return(c, e)
    );
    assert!(!s.allows_return(SceneControl { pending: true, ..c }, e));
    assert!(!s.allows_return(
        SceneControl {
            sample_48k: None,
            ..c
        },
        e
    ));
    let mut wire = serde_json::to_value(crate::team::LiveCue::ReturnMedia { edit: e }).unwrap();
    assert_eq!(wire["kind"], "return_media");
    wire["backup"] = true.into();
    assert!(serde_json::from_value::<crate::team::LiveCue>(wire).is_err());
}

#[test]
fn team_media_fade_scopes_the_command_to_one_public_audio_path() {
    let (s, c, e) = fixture();
    assert!(s.allows(c, e));
    assert_eq!(e.local().targets.lanes(), [Some(20), None, None]);
    for change in [
        Edit { revision: 4, ..e },
        Edit {
            scene_revision: 3,
            ..e
        },
        Edit { target: 101, ..e },
        Edit {
            fade_ms: 10001,
            ..e
        },
        Edit { target: 100, ..e },
    ] {
        assert!(!s.allows(c, change));
    }
    assert!(!Status { fresh: false, ..s }.allows(c, e));
    assert!(!Status { pending: true, ..s }.allows(c, e));
    assert!(
        !Status {
            reading: Reading {
                pending: true,
                ..s.reading
            },
            ..s
        }
        .allows(c, e)
    );
    for change in [
        SceneControl { backup: true, ..c },
        SceneControl { pending: true, ..c },
        SceneControl { revision: 5, ..c },
        SceneControl {
            sample_48k: Some(1920),
            ..c
        },
        SceneControl {
            sample_48k: None,
            ..c
        },
    ] {
        assert!(!s.allows(change, e));
    }
    let mut wire = serde_json::to_value(e).unwrap();
    wire["monitor"] = 50.into();
    assert!(serde_json::from_value::<Edit>(wire).is_err());
}

#[test]
fn team_media_fade_rejects_out_of_order_and_unbounded_readings() {
    let (s, _, e) = fixture();
    let last = Receipt {
        id: 4,
        edit: Edit { revision: 2, ..e },
        sample_48k: 1100,
        from: Some(FULL),
    };
    let r = Reading {
        last: Some(last),
        ..s.reading
    };
    assert!(r.valid());
    for invalid in [
        Reading {
            current: FULL + 1,
            ..r
        },
        Reading {
            remaining_ms: 10001,
            ..r
        },
        Reading { target: 20000, ..r },
        Reading {
            through_48k: 1000,
            ..r
        },
        Reading {
            scene_revision: 3,
            ..r
        },
        Reading { revision: 2, ..r },
        Reading {
            last: Some(Receipt { id: 0, ..last }),
            ..r
        },
    ] {
        assert!(!invalid.valid());
    }
}

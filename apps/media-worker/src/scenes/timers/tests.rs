use super::*;
use orange_program::scene::{
    timer::{Timer, live::Action},
    transition::Transition,
};

fn setup() -> (Switcher, Edit) {
    let mut scene = Scene::new(1, "Clocks".into());
    scene
        .add(Input::Timer {
            timer: Timer {
                countdown: Some(3),
                ..Default::default()
            },
        })
        .unwrap();
    scene
        .add(Input::Timer {
            timer: Timer {
                countdown: None,
                ..Default::default()
            },
        })
        .unwrap();
    let s = Switcher::default();
    s.published(&scene, 48000);
    s.advance_auto(72000, Some(1), 0);
    let edit = Edit {
        version: 0,
        revision: 0,
        gate: 1,
        link: Link::Free,
        layer: 1,
        action: Action::Pause,
    };
    (s, edit)
}

#[test]
fn queue_rejects_stale_edits_and_cancels_if_standby_wins_the_frame() {
    let (s, edit) = setup();
    for bad in [
        Edit { layer: 3, ..edit },
        Edit {
            revision: 1,
            ..edit
        },
        Edit { version: 1, ..edit },
        Edit { gate: 0, ..edit },
        Edit {
            link: Link::Automatic { revision: 1 },
            ..edit
        },
    ] {
        assert!(s.edit_timer(bad, 1).is_err());
    }
    assert_eq!(s.edit_timer(edit, 1), Ok(1));
    assert!(s.edit_timer(edit, 1).is_err());
    let view = s.status();
    assert_eq!(view["timers"]["pending"], true);
    assert_eq!(view["timers"]["items"][0]["paused"], false);
    assert!(
        s.request(0, Scene::new(2, "Other".into()), Transition::default())
            .is_err()
    );
    s.advance_auto(73920, None, 0);
    let view = s.status();
    assert_eq!(view["timers"]["cancelled"], true);
    assert_eq!(view["timers"]["pending"], false);
    assert_eq!(view["timers"]["items"][0]["paused"], false);
    assert!(s.edit_timer(edit, 1).is_err());
    s.edit_timer(
        Edit {
            revision: 1,
            gate: 2,
            ..edit
        },
        2,
    )
    .unwrap();
    s.advance_auto(75840, Some(2), 0);
    let item = &s.status()["timers"]["items"][0];
    assert_eq!(item["paused"], true);
    let left = s.status()["countdowns"][0]["remaining_ms"].clone();
    s.advance_auto(240000, Some(2), 0);
    assert_eq!(s.status()["countdowns"][0]["remaining_ms"], left);
    assert_eq!(s.status()["timers"]["items"][1]["reading"], 4);
}

#[test]
fn countdown_cannot_be_paused_after_the_end_but_can_be_restarted_when_unbound() {
    let (s, edit) = setup();
    s.advance_auto(192000, Some(1), 0);
    assert!(s.edit_timer(edit, 1).is_err());
    assert_eq!(s.status()["countdowns"][0]["remaining_ms"], 0);
    s.edit_timer(
        Edit {
            action: Action::Restart,
            ..edit
        },
        1,
    )
    .unwrap();
    s.advance_auto(193920, Some(1), 0);
    assert_eq!(s.status()["countdowns"][0]["remaining_ms"], 3000);
    let mut other = Scene::new(2, "Other".into());
    other
        .add(Input::Timer {
            timer: Timer::default(),
        })
        .unwrap();
    s.published(&other, 200000);
    // A new visit is only committed by an actual accepted take.
    assert_eq!(s.status()["timers"]["revision"], 1);
}

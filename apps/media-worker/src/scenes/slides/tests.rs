use super::*;
use orange_program::scene::{
    Input,
    slideshow::{Action, Slide},
    transition::Transition,
};

#[test]
fn slideshow_pending_commands_are_scoped_to_one_take_and_standby_gate() {
    let mut scene = Scene::new(7, "One".into());
    scene
        .add(Input::Slideshow {
            show: Show {
                slides: vec![Slide {
                    digest: "a".repeat(64),
                    duration_ms: 1400,
                }],
                ..Default::default()
            },
        })
        .unwrap();
    let s = Switcher::default();
    s.published(&scene, 48000);
    s.advance_auto(52000, Some(12), 0);
    let request = Edit {
        link: Link::Free,
        layer: 1,
        version: 0,
        revision: 0,
        gate: 12,
        action: Action::Pause,
    };
    for bad in [
        Edit {
            version: 1,
            ..request
        },
        Edit {
            gate: 13,
            ..request
        },
        Edit {
            revision: 1,
            ..request
        },
        Edit {
            layer: 2,
            ..request
        },
        Edit {
            action: Action::Resume,
            ..request
        },
        Edit {
            action: Action::Jump { page: 2 },
            ..request
        },
    ] {
        assert!(s.edit_slides(bad, 12).is_err());
    }
    assert_eq!(s.edit_slides(request, 12), Ok(1));
    assert!(s.edit_slides(request, 12).is_err());
    let next = Scene::new(8, "Blank".into());
    assert!(s.request(0, next.clone(), Transition::default()).is_err());
    // A gate change must abandon the edit before accessing either canvas.
    let mut blank = Prepared::new(next.clone(), Some(&s)).unwrap();
    s.commit_slides(&mut blank, 54000, None);
    let status = s.status();
    assert_eq!(status["slideshows"]["last"]["applied"], false);
    assert_eq!(status["slideshows"]["items"][0]["paused"], false);
    assert_eq!(s.request(0, next.clone(), Transition::default()), Ok(1));
    assert!(s.begin_frame(56000).is_some());
    assert!(
        s.edit_slides(
            Edit {
                revision: 1,
                ..request
            },
            12
        )
        .is_err()
    );
    s.published(&next, 56000);
    assert_eq!(s.status()["slideshows"]["revision"], 0);
    assert_eq!(s.status()["slideshows"]["items"], json!([]));
}

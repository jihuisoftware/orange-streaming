use super::*;
fn script(visit: u64, mark: Option<(u32, Action)>) -> Option<ScriptFrame> {
    Some(ScriptFrame {
        segment: Some(1),
        cycle: 1,
        visit,
        mark: mark.map(|(at_ms, action)| Mark { at_ms, action }),
    })
}

#[test]
fn script_gestures_never_preempt_manual_actions_or_repeat_a_skipped_mark() {
    let mut state = State::default();
    let scope = Some(live());
    state.tick(scope, pose(0, 0), None);
    let rev = state
        .enqueue(
            Edit {
                revision: state.revision,
                action: Action::Greet,
            },
            2,
            6,
        )
        .unwrap();
    let f = script(1, Some((0, Action::Blink)));
    let (picture, _, cue) = state.tick(scope, pose(1920, 72), f);
    assert!(picture.pose.greeting && picture.pose.mouth == 72);
    assert_eq!(cue.unwrap().outcome, Outcome::ManualPriority);
    let (_, ended, cue) = state.tick(scope, pose(3840, 63), script(1, Some((40, Action::Stop))));
    assert!(ended.is_none());
    assert_eq!(cue.unwrap().outcome, Outcome::ManualPriority);
    assert_eq!(state.revision, rev);
    let (_, _, cue) = state.tick(scope, pose(54000, 0), f);
    assert!(cue.is_none());
    let (_, _, cue) = state.tick(scope, pose(56000, 0), script(2, Some((0, Action::Blink))));
    assert_eq!(cue.unwrap().outcome, Outcome::Started);
}

#[test]
fn script_gestures_stop_on_insert_and_reenter_only_on_a_new_visit() {
    let mut state = State::default();
    let scope = Some(live());
    let f = script(1, Some((0, Action::Greet)));
    let (picture, _, receipt) = state.tick(scope, pose(0, 10), f);
    assert_eq!(receipt.unwrap().outcome, Outcome::Started);
    assert!(picture.pose.greeting);
    let (picture, end, _) = state.tick(scope, pose(1920, 88), None);
    assert_eq!(end.unwrap().phase, Phase::Cancelled);
    assert!(picture.pose.mouth == 88 && !picture.pose.greeting);
    assert!(state.tick(scope, pose(3840, 0), f).2.is_none());
    let (_, _, receipt) = state.tick(scope, pose(5760, 0), script(2, Some((0, Action::Greet))));
    let id = receipt.unwrap().gesture_revision.unwrap();
    let (_, end, receipt) = state.tick(scope, pose(7680, 0), script(2, Some((40, Action::Stop))));
    assert_eq!(end.unwrap().revision, id);
    assert_eq!(receipt.unwrap().gesture_revision, Some(id));
    let (_, _, receipt) = state.tick(scope, pose(9600, 0), script(2, Some((80, Action::Stop))));
    assert_eq!(receipt.unwrap().outcome, Outcome::Idle);
}

#[test]
fn script_gestures_record_missing_support_without_touching_the_voice() {
    let mut state = State::default();
    let mut binding = live();
    binding.controls.blink = false;
    let (picture, _, receipt) = state.tick(
        Some(binding),
        pose(0, 87),
        script(1, Some((0, Action::Blink))),
    );
    let receipt = receipt.unwrap();
    assert!(receipt.valid() && receipt.outcome == Outcome::Unsupported);
    assert_eq!(picture.pose.mouth, 87);
    assert!(state.last.is_none());
    let (_, _, receipt) = state.tick(None, pose(1920, 19), script(1, Some((40, Action::Greet))));
    assert_eq!(receipt.unwrap().outcome, Outcome::Unavailable);
}
use orange_avatar::layer::pose;
fn live() -> Scope {
    Scope {
        pid: 43,
        controls: Gestures {
            greet_ms: 1000,
            blink: true,
            eased: true,
        },
        scene: Some(4),
        cover: 2,
        host: 6,
    }
}
fn start(s: &mut State) -> u64 {
    let changed = s.advance(Some(live()), pose(9600, 0));
    assert!(changed.1.is_none());
    let edit = Edit {
        revision: s.revision,
        action: Action::Greet,
    };
    assert!(s.enqueue(edit, 0, 6).is_err());
    assert!(s.enqueue(edit, 2, 7).is_err());
    let next = s.enqueue(edit, 2, 6).unwrap();
    assert!(s.enqueue(edit, 2, 6).is_err());
    next
}

#[test]
fn presenter_gesture_uses_the_programme_clock_and_keeps_lip_sync() {
    let mut s = State::default();
    let revision = start(&mut s);
    for (offset, expected) in [(0, 0), (120, 50), (240, 100), (500, 100), (880, 50)] {
        let (picture, end) = s.advance(Some(live()), pose(11520 + offset * 48, 76));
        assert!(end.is_none());
        assert!(picture.pose.greeting);
        assert_eq!(picture.pose.mouth, 76);
        assert_eq!(picture.pose.greeting_ms, offset as u32);
        assert_eq!(picture.pose.greeting_strength, Some(expected));
    }
    let (picture, end) = s.advance(Some(live()), pose(59520, 73));
    let e = end.unwrap();
    assert_eq!(e.revision, revision);
    assert_eq!(e.phase, Phase::Missed);
    assert!(e.valid());
    assert!(!picture.pose.greeting && picture.pose.mouth == 73);
    assert!(
        s.enqueue(
            Edit {
                revision,
                action: Action::Stop
            },
            2,
            6
        )
        .is_err()
    );
}

#[test]
fn presenter_gesture_cannot_cross_scene_cover_handoff_or_renderer_changes() {
    for next in [
        None,
        Some(Scope {
            scene: Some(5),
            ..live()
        }),
        Some(Scope { cover: 3, ..live() }),
        Some(Scope { host: 7, ..live() }),
        Some(Scope { pid: 73, ..live() }),
    ] {
        for sent in [false, true] {
            let mut s = State::default();
            let rev = start(&mut s);
            if sent {
                s.advance(Some(live()), pose(11520, 0));
            }
            let (picture, end) = s.advance(next, pose(13440, 23));
            assert!(!picture.pose.greeting);
            assert_eq!(end.is_some(), sent);
            if let Some(event) = end {
                assert!(event.phase == Phase::Cancelled && event.valid());
            }
            assert!(s.queued.is_none());
            assert!(s.revision > rev);
            assert!(
                s.enqueue(
                    Edit {
                        revision: rev,
                        action: Action::Blink
                    },
                    2,
                    6
                )
                .is_err()
            );
        }
    }
}

#[test]
fn presenter_gesture_replacement_and_stop_do_not_suppress_automatic_blink() {
    let controller = Controller::default();
    let mut s = controller.0.lock().unwrap();
    let rev = start(&mut s);
    s.advance(Some(live()), pose(11520, 0));
    drop(s);
    controller.encoded(11520, false);
    controller.encoded(13440, true);
    controller.encoded(15360, true);
    let mut s = controller.0.lock().unwrap();
    let r = s
        .enqueue(
            Edit {
                revision: rev,
                action: Action::Blink,
            },
            2,
            6,
        )
        .unwrap();
    let (p, end) = s.advance(Some(live()), pose(17280, 53));
    assert!(p.pose.blink && !p.pose.greeting);
    let e = end.unwrap();
    assert_eq!(e.phase, Phase::Stopped);
    assert_eq!(e.rendered_48k, Some(13440));
    assert!(e.valid());
    s.enqueue(
        Edit {
            revision: r,
            action: Action::Stop,
        },
        2,
        6,
    )
    .unwrap();
    let (p, e) = s.advance(Some(live()), pose(19200, 0));
    assert!(!p.pose.blink);
    assert_eq!(e.unwrap().phase, Phase::Stopped);
    assert!(s.advance(Some(live()), pose(168960, 0)).0.pose.blink);
}

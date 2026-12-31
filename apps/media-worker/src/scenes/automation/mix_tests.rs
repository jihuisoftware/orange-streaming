use super::*;
use orange_program::{
    mix::memory::{Action, Edit, Slot},
    scene::{Scene, transition::Transition},
};

fn armed() -> (Switcher, Edit) {
    let s = Switcher::default();
    s.published(&Scene::new(1, "A".into()), 0);
    s.advance_auto(1920, Some(2), 0);
    let request = Request {
        expected: 0,
        gate: 2,
        prior: 0,
        trigger: Trigger::After { seconds: 2 },
        transition: Transition::default(),
    };
    let target = Scene::new(2, "B".into());
    let id = "b".repeat(32);
    s.reserve_preload(id.clone(), 0, 2)
        .unwrap()
        .install(s.load_assets(target.clone()).unwrap())
        .unwrap();
    let (reservation, assets) = s.reserve_auto(&id, request, &target).unwrap();
    let mut ready = s.activate(assets).unwrap();
    let edit = Edit {
        fade_ms: 0,
        action: Action::Recall,
        slot: Slot::B,
        revision: 5,
        mix: 9,
        gate: 2,
        locks: 3,
    };
    ready.mix_recall = Some(edit);
    reservation.schedule(request, ready).unwrap();
    (s, edit)
}

fn event(s: &Switcher) -> Event {
    let e: Event = serde_json::from_value(s.status()["automatic"]["event"].clone()).unwrap();
    assert!(e.valid());
    assert_eq!(e.mix_slot, Some(Slot::B));
    e
}

#[test]
fn automatic_mix_rechecks_while_paused_and_after_trigger() {
    let (s, _) = armed();
    assert_eq!(s.adjust_delay(1, 2, DelayAction::Pause), Ok(2));
    assert_eq!(event(&s).phase, Phase::Armed);
    s.advance_checked(3840, Some(2), 0, |_| false);
    let invalid = event(&s);
    assert_eq!(invalid.phase, Phase::MixChanged);
    assert!(invalid.triggered_48k.is_none());
    assert!(
        !Event {
            mix_slot: None,
            ..invalid
        }
        .valid()
    );
    assert!(s.control_auto(2, true, Some(2)).is_err());
    s.advance_checked(120000, Some(2), 0, |_| true);
    assert!(
        s.begin_frame_with(120000, |_| panic!("cancelled"))
            .is_none()
    );
    assert_eq!(s.status()["version"], 0);

    let (s, edit) = armed();
    s.advance_checked(97920, Some(2), 0, |e| e == edit);
    assert_eq!(event(&s).phase, Phase::Triggered);
    assert!(s.begin_frame_with(97920, |_| false).is_none());
    assert_eq!(event(&s).phase, Phase::MixChanged);
    assert_eq!(event(&s).triggered_48k, Some(97920));
    assert_eq!(s.status()["pending"], false);
    assert_eq!(s.status()["version"], 0);
    s.finish_auto();
    assert_eq!(event(&s).phase, Phase::MixChanged);
}

#[test]
fn automatic_mix_uses_one_review_after_delay_edits_and_honours_cover() {
    let (s, _) = armed();
    s.control_auto(1, true, Some(2)).unwrap();
    s.advance_checked(3840, None, 0, |_| panic!("standby wins"));
    assert_eq!(event(&s).phase, Phase::Covered);
    assert!(s.begin_frame(3840).is_none());

    let (s, edit) = armed();
    s.adjust_delay(1, 2, DelayAction::Extend).unwrap();
    assert!(event(&s).action_label().contains("混音 B"));
    s.control_auto(2, true, Some(2)).unwrap();
    s.advance_checked(3840, Some(2), 0, |e| e == edit);
    let next = s.begin_frame_with(3840, |e| e == edit).unwrap();
    assert_eq!(s.published(&next.scene, 3840), Some(1));
    assert_eq!(event(&s).phase, Phase::Applied);
    assert!(event(&s).early);
    assert_eq!(s.status()["mix_take"]["slot"], "B");
    assert!(s.begin_frame_with(5760, |_| panic!("duplicate")).is_none());
}

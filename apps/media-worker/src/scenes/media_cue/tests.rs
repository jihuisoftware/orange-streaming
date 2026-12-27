use super::super::Scene;
use super::*;
use orange_program::scene::media::Transport;

fn edit(action: Action) -> Edit {
    Edit {
        target: Target {
            layer: 1,
            version: 0,
            gate: 2,
            media_revision: 0,
            source_ms: 1234,
        },
        action,
        revision: 1,
    }
}
fn setup(phase: Phase) -> (Switcher, Prepared) {
    let s = Switcher::default();
    let scene = Scene::new(1, "Cue".into());
    s.published(&scene, 0);
    s.advance_auto(1920, Some(2), 0);
    s.state.lock().unwrap().cue.status = Status {
        revision: 1,
        slot: Some(Slot {
            target: edit(Action::Play).target,
            phase,
            expires_48k: 9600,
        }),
        last: None,
    };
    let ready = Prepared::new(scene, Some(&s)).unwrap();
    (s, ready)
}
#[test]
fn media_cue_changed_review_cannot_take_over_a_newer_position() {
    let (s, _) = setup(Phase::Ready);
    let good = edit(Action::Play);
    for i in 0..6 {
        let mut wrong = good;
        match i {
            0 => wrong.revision += 1,
            1 => wrong.target.source_ms += 1,
            2 => wrong.target.layer += 1,
            3 => wrong.target.version += 1,
            4 => wrong.target.media_revision += 1,
            _ => wrong.target.gate += 1,
        }
        assert_eq!(s.edit_media_cue(wrong, 2), Err(CHANGED));
    }
    assert_eq!(s.edit_media_cue(good, 2), Ok(2));
    assert_eq!(s.edit_media_cue(good, 2), Err(CHANGED));
    assert!(s.transport(0, 0, 1, Transport::Restart).is_err());
    let mut invalid = serde_json::to_value(good).unwrap();
    invalid["target"]["path"] = "other.mov".into();
    assert!(serde_json::from_value::<Edit>(invalid).is_err());
}
#[test]
fn media_cue_gate_take_timeout_or_decoder_failure_keep_the_old_media_revision() {
    for cause in 0..5 {
        let (s, mut ready) = setup(Phase::Ready);
        s.edit_media_cue(edit(Action::Hold), 2).unwrap();
        if cause == 1 {
            s.request(0, Scene::new(2, "Next".into()), Default::default())
                .unwrap();
        }
        let at = if cause == 2 { 9600 } else { 3840 };
        let gate = match cause {
            0 => None,
            3 => Some(4),
            _ => Some(2),
        };
        s.advance_media_cue(&mut ready, at, gate);
        let state = s.state.lock().unwrap();
        assert_eq!(state.media_revision, 0);
        let event = state.cue.status.last.unwrap();
        assert_eq!(
            event.outcome,
            match cause {
                2 => Outcome::Expired,
                4 => Outcome::Failed,
                _ => Outcome::Changed,
            }
        );
        assert!(!event.outcome.applied() && event.valid());
        assert!(state.cue.status.slot.is_none() && !state.cue.pending());
    }
}
#[test]
fn media_cue_allows_discard_during_read_and_times_out_without_confirmation() {
    for action in [None, Some(Action::Discard)] {
        let (s, mut ready) = setup(Phase::Preparing);
        assert!(s.edit_media_cue(edit(Action::Play), 2).is_err());
        if let Some(a) = action {
            s.edit_media_cue(edit(a), 2).unwrap();
        }
        s.advance_media_cue(
            &mut ready,
            if action.is_some() { 3840 } else { 9600 },
            Some(2),
        );
        let state = s.state.lock().unwrap();
        assert_eq!(
            state.cue.status.last.unwrap().outcome,
            if action.is_some() {
                Outcome::Discarded
            } else {
                Outcome::Expired
            }
        );
        assert!(state.cue.status.slot.is_none() && !state.cue.pending());
    }
}

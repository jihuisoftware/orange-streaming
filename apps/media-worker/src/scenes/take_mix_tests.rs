use super::*;
use crate::mixer::Mixer;
use orange_program::mix::{
    Levels, input_mute,
    memory::{Action, Slot},
};

fn linked(s: &Switcher, edit: MixRecall, transition: Transition) -> Scene {
    let scene = Scene::new(2, "B".into());
    let key = "1".repeat(32);
    let load = s.reserve_preload(key.clone(), 0, edit.gate).unwrap();
    load.install(s.load_assets(scene.clone()).unwrap()).unwrap();
    let prepared = s
        .consume_for_take(&key, 0, edit.gate, scene.clone(), transition, Some(edit))
        .unwrap();
    assert_eq!(s.enqueue(0, prepared), Ok(1));
    scene
}

fn edit() -> MixRecall {
    MixRecall {
        fade_ms: 0,
        action: Action::Recall,
        slot: Slot::A,
        revision: 1,
        mix: 1,
        gate: 4,
        locks: 0,
    }
}

#[test]
fn linked_take_never_runs_a_recall_without_a_ready_matching_preload() {
    let s = Switcher::default();
    s.published(&Scene::new(1, "A".into()), 0);
    let key = "2".repeat(32);
    let target = Scene::new(2, "B".into());
    let load = s.reserve_preload(key.clone(), 0, 4).unwrap();
    let request =
        |scene| s.consume_for_take(&key, 0, 4, scene, Transition::default(), Some(edit()));
    assert!(request(target.clone()).is_err());
    load.install(s.load_assets(target).unwrap()).unwrap();
    assert!(request(Scene::new(3, "C".into())).is_err());
    assert!(
        s.begin_frame_with(1920, |_| panic!("invalid scene must never recall"))
            .is_none()
    );
    assert_eq!(s.status()["version"], 0);
    assert_eq!(s.status()["preload"]["ready"], true);
}

#[test]
fn linked_take_keeps_scene_and_mix_on_revision_change() {
    for race in ["gate", "version", "memory", "locks", "sample"] {
        let s = Switcher::default();
        s.published(&Scene::new(1, "A".into()), 0);
        let mixer = Mixer::new(None);
        let mut inputs = mixer.open(None);
        let recall = edit();
        inputs.mix(0, &[1; 1920]);
        let save = MixRecall {
            action: Action::Store,
            revision: 0,
            mix: 0,
            ..recall
        };
        mixer.memory(save, 4).unwrap();
        let mut alternate = Levels::default();
        alternate.routes.stream.programme = false;
        mixer.set(0, alternate).unwrap();
        inputs.mix(1920, &[1; 1920]);
        mixer.check_take(recall, 4).unwrap();
        linked(&s, recall, Transition::default());
        match race {
            "version" => {
                mixer.set(1, alternate).unwrap();
            }
            "memory" => {
                mixer
                    .memory(
                        MixRecall {
                            action: Action::Clear,
                            ..recall
                        },
                        4,
                    )
                    .unwrap();
            }
            "locks" => {
                mixer
                    .input_mute(
                        input_mute::Edit::Mute {
                            input: input_mute::Input::Both,
                        },
                        None,
                    )
                    .unwrap();
            }
            _ => {}
        }
        let before = mixer.snapshot();
        let gate = if race == "gate" { 5 } else { 4 };
        let sample = if race == "sample" { 5760 } else { 3840 };
        inputs.begin();
        assert!(
            s.begin_frame_with(sample, |e| inputs.recall_for_take(e, gate, sample).is_ok())
                .is_none(),
            "{race}"
        );
        let after = s.status();
        assert_eq!(after["id"], 1);
        assert_eq!(after["version"], 0);
        assert_eq!(after["mix_take"]["failed"], true);
        assert_eq!(after["pending"], false);
        assert_eq!(mixer.snapshot()["memory"], before["memory"]);
        assert_eq!(mixer.snapshot()["levels"], before["levels"]);
        assert_eq!(mixer.snapshot()["version"], before["version"]);
    }
}

#[test]
fn linked_take_latches_once_at_transition_start_and_distinguishes_retries() {
    let s = Switcher::default();
    s.published(&Scene::new(1, "A".into()), 0);
    let mixer = Mixer::new(None);
    let mut inputs = mixer.open(None);
    let recall = edit();
    inputs.mix(0, &[0; 1600]);
    mixer
        .memory(
            MixRecall {
                action: Action::Store,
                revision: 0,
                mix: 0,
                ..recall
            },
            4,
        )
        .unwrap();
    let mut alternate = Levels::default();
    alternate.programme.percent = 25;
    alternate.routes.recording.programme = false;
    alternate.routes.monitor.programme = false;
    mixer.set(0, alternate).unwrap();
    inputs.mix(1600, &[0; 1600]);
    let transition = Transition {
        effect: orange_program::scene::transition::Effect::Dissolve,
        duration_ms: 600,
    };
    let target = linked(&s, recall, transition);
    let retry = |edit| s.consume_for_take(&"1".repeat(32), 0, 4, target.clone(), transition, edit);
    assert!(retry(None).is_err());
    assert!(
        retry(Some(MixRecall {
            slot: Slot::B,
            ..recall
        }))
        .is_err()
    );
    assert!(matches!(retry(Some(recall)), Ok(Stage::AlreadyAccepted(1))));
    assert_eq!(inputs.begin(), alternate);
    let next = s
        .begin_frame_with(3200, |e| inputs.recall_for_take(e, 4, 3200).is_ok())
        .unwrap();
    assert!(retry(None).is_err());
    assert!(matches!(retry(Some(recall)), Ok(Stage::AlreadyAccepted(1))));
    // An edit accepted after the boundary must wait until the next frame.
    mixer.set(2, alternate).unwrap();
    let block = inputs.mix_scene(3200, &[[800; 1600]; 3], &[0; 1600]);
    for bus in [block.stream, block.recording, block.monitor] {
        assert_eq!(bus.pcm, [800; 1600]);
    }
    assert_eq!(mixer.snapshot()["applied_sample"], 3200);
    assert_eq!(s.published(&next.scene, 3200), None);
    assert_eq!(s.status()["transition"]["start_sample_48k"], 3200);
    assert_eq!(s.published(&next.scene, 3200 + 28800), Some(1));
    assert_eq!(s.status()["mix_take"]["slot"], "A");
    assert_eq!(s.status()["mix_take"]["start_sample_48k"], 3200);
    assert!(matches!(retry(Some(recall)), Ok(Stage::AlreadyAccepted(1))));
    assert!(retry(None).is_err());
    assert_eq!(mixer.snapshot()["memory"]["revision"], 2);
    assert_eq!(inputs.begin(), alternate);
}

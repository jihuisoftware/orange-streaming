use super::*;
use orange_program::mix::{Levels, input_mute, memory::Slot};

fn edit(action: Action, slot: Slot, revision: u64, mix: u64) -> Edit {
    Edit {
        action,
        slot,
        revision,
        mix,
        gate: 8,
        locks: 0,
    }
}

#[test]
fn memories_restore_the_entire_mix_on_one_block_and_keep_the_master_mute() {
    use Action::*;
    use Slot::*;
    let mixer = Mixer::new(None);
    let mut src = mixer.open(None);
    let render =
        |src: &mut super::super::Sources<'_>, n| src.mix_scene(n, &[[1000; 1920]; 3], &[200; 1920]);
    let save = edit(Store, A, 0, 0);
    assert!(mixer.memory(save, 8).is_err());
    render(&mut src, 0);
    assert_eq!(mixer.memory(save, 8), Ok(1));
    assert!(mixer.memory(save, 8).is_err());
    let mut next = Levels::default();
    next.programme.percent = 50;
    next.routes.stream.presenter = false;
    next.routes.recording.programme = false;
    next.routes.monitor.programme = false;
    next.routes.monitor.presenter = false;
    next.effects.mic_compressor = Some(Default::default());
    next.ducking.hold_ms = 125;
    mixer.set(0, next).unwrap();
    assert!(mixer.memory(edit(Store, B, 1, 1), 8).is_err());
    render(&mut src, 1920);
    assert_eq!(mixer.memory(edit(Store, B, 1, 1), 8), Ok(2));
    let recall = edit(Recall, A, 2, 1);
    assert!(mixer.memory(recall, 9).is_err());
    assert!(mixer.memory(edit(Recall, A, 2, 0), 8).is_err());
    src.begin();
    assert_eq!(mixer.memory(recall, 8), Ok(3));
    assert!(mixer.memory(recall, 8).is_err());
    let old = render(&mut src, 3840);
    assert_eq!(old.stream.pcm[100], 500);
    assert_eq!(old.recording.pcm[100], 200);
    assert_eq!(old.monitor.pcm[100], 0);
    let now = render(&mut src, 5760);
    assert_eq!(now.stream.pcm[100], 1200);
    assert_eq!(now.recording.pcm[100], 1200);
    assert_eq!(now.monitor.pcm[100], 1200);
    assert_eq!(mixer.snapshot()["applied_sample"], 5760);
    mixer
        .set(
            2,
            Levels {
                mute_all: true,
                ..Default::default()
            },
        )
        .unwrap();
    render(&mut src, 7680);
    assert_eq!(mixer.memory(edit(Recall, B, 3, 3), 8), Ok(4));
    next.mute_all = true;
    assert_eq!(mixer.state.lock().unwrap().levels, next);
    assert_eq!(render(&mut src, 9600).stream.pcm, [0; 1920]);
    assert_eq!(mixer.memory(edit(Clear, A, 4, 4), 8), Ok(5));
    assert!(mixer.memory(edit(Recall, A, 5, 4), 8).is_err());
    assert_eq!(mixer.snapshot()["version"], 4);
}

#[test]
fn changes_to_device_identity_and_input_protection_fence_memory_edits() {
    let mixer = Mixer::new(None);
    let mut src = mixer.open(None);
    src.mix(0, &[100; 1920]);
    let save = edit(Action::Store, Slot::A, 0, 0);
    mixer
        .input_mute(
            input_mute::Edit::Mute {
                input: input_mute::Input::Both,
            },
            None,
        )
        .unwrap();
    assert!(mixer.memory(save, 8).is_err());
    src.mix(1920, &[100; 1920]);
    assert!(mixer.memory(save, 8).is_err());
    let save = Edit { locks: 1, ..save };
    assert_eq!(mixer.memory(save, 8), Ok(1));
    let mut s = mixer.state.lock().unwrap();
    s.mic = json!({"active":true,"instance":1,"reconnects":0});
    s.check_memory_inputs(
        &json!({"active":true,"instance":1,"reconnects":1}),
        &Value::Null,
    );
    assert_eq!(s.memory.revision, 2);
    assert!(s.memory.slots.iter().all(Option::is_none));
    s.mic = json!({"active":false});
    assert!(!s.memory_status().ready);
    drop(s);
    assert!(
        mixer
            .memory(
                Edit {
                    revision: 1,
                    ..save
                },
                8
            )
            .is_err()
    );
}

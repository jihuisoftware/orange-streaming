use super::*;
use orange_program::mix::{Levels, input_mute, memory::Slot};

fn edit(action: Action, slot: Slot, revision: u64, mix: u64) -> Edit {
    Edit {
        fade_ms: 0,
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
    next.effects.mic_eq = Some(orange_program::mix::SpeechEq {
        low_db: -6,
        ..Default::default()
    });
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

#[test]
fn recall_fade_starts_on_application_and_reports_the_remaining_programme_time() {
    let mixer = Mixer::new(None);
    let mut src = mixer.open(None);
    let render =
        |s: &mut super::super::Sources<'_>, at| s.mix_scene(at, &[[10000; 1920]; 3], &[0; 1920]);
    render(&mut src, 0);
    let save = edit(Action::Store, Slot::A, 0, 0);
    assert!(
        mixer
            .memory(
                Edit {
                    fade_ms: 1000,
                    ..save
                },
                8
            )
            .is_err()
    );
    mixer.memory(save, 8).unwrap();
    let mut other = Levels::default();
    other.programme.percent = 20;
    other.routes.recording.programme = false;
    mixer.set(0, other).unwrap();
    render(&mut src, 1920);
    src.begin();
    let recall = Edit {
        fade_ms: 1000,
        ..edit(Action::Recall, Slot::A, 1, 1)
    };
    assert!(
        mixer
            .check_take(
                Edit {
                    fade_ms: 10001,
                    ..recall
                },
                8
            )
            .is_err()
    );
    mixer.memory(recall, 8).unwrap();
    assert_eq!(render(&mut src, 3840).stream.pcm, [2000; 1920]);
    assert!(mixer.snapshot()["memory_fade"]["start_sample_48k"].is_null());
    let on = render(&mut src, 5760);
    assert_eq!(on.stream.pcm[0], 2000);
    assert_eq!(on.recording.pcm[0], 0);
    let snapshot = mixer.snapshot();
    assert_eq!(snapshot["memory_fade"]["remaining_ms"], 960);
    assert_eq!(snapshot["memory_fade"]["start_sample_48k"], 5760);
    assert_eq!(snapshot["memory"]["ready"], false);
    assert!(mixer.memory(edit(Action::Store, Slot::B, 2, 2), 8).is_err());
    let mid = render(&mut src, 5760 + 24000);
    assert_eq!(mid.stream.pcm[0], 6000);
    assert_eq!(mid.recording.pcm[0], 5000);
    render(&mut src, 5760 + 48000 - 1920);
    assert!(mixer.snapshot()["memory_fade"].is_null());
    assert_eq!(mixer.snapshot()["memory"]["ready"], true);
    assert_eq!(render(&mut src, 5760 + 48000).monitor.pcm, [10000; 1920]);
}

#[test]
fn recall_fade_honours_full_screen_routing_and_immediate_manual_override() {
    let mixer = Mixer::new(None);
    let mut src = mixer.open(None);
    src.mix(0, &[10000; 1600]);
    mixer.memory(edit(Action::Store, Slot::A, 0, 0), 8).unwrap();
    let mut other = Levels::default();
    other.programme.percent = 20;
    other.routes.stream.programme = false;
    mixer.set(0, other).unwrap();
    src.mix(1600, &[10000; 1600]);
    let recall = Edit {
        fade_ms: 1000,
        ..edit(Action::Recall, Slot::A, 1, 1)
    };
    src.begin();
    src.recall_for_take(recall, 8, 3200).unwrap();
    let first = src.mix(3200, &[10000; 1600]);
    assert_eq!(first.stream.pcm[0], 0);
    assert_eq!(first.recording.pcm[0], 2000);
    src.begin();
    mixer
        .set(
            2,
            Levels {
                mute_all: true,
                ..Default::default()
            },
        )
        .unwrap();
    let prior = src.mix(4800, &[10000; 1600]);
    assert!(prior.recording.pcm[0] > 2000 && prior.recording.pcm[0] < 3000);
    assert_eq!(src.mix(6400, &[10000; 1600]).stream.pcm, [0; 1600]);
    assert!(mixer.snapshot()["memory_fade"].is_null());
    assert!(mixer.memory(recall, 8).is_err());
}

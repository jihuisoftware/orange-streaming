use super::*;
use orange_program::mix::input_mute::{Input, Outcome, Status};
fn status(m: &Mixer) -> Status {
    serde_json::from_value(m.snapshot()["input_mute"].clone()).unwrap()
}

#[test]
fn input_mute_lasts_through_fader_edits_and_cancels_racing_releases() {
    let mixer = Mixer::new(None);
    let mut sources = mixer.open(None);
    let gates = crate::standby::Standby::default();
    let mut step = |n: u64, covered: bool| {
        sources.begin();
        if covered {
            sources.silence();
        } else {
            sources.input_release_gate(&gates, gates.frame());
        }
        let out = sources.mix_scene(n * 1600, &[[1024; 1600]; 3], &[256; 1600]);
        assert_eq!(out.monitor.pcm, [if covered { 0 } else { 1280 }; 1600]);
        assert_eq!(out.recording.pcm, out.stream.pcm);
        status(&mixer)
    };
    mixer
        .input_mute(Edit::Mute { input: Input::Both }, None)
        .unwrap();
    assert!(status(&mixer).pending);
    let s = step(0, false);
    assert!(s.locks().holds(Input::Both));
    let release = |s: Status, mix| Edit::Release {
        input: Input::Microphone,
        revision: s.revision(),
        mix,
        gate: 0,
        through_48k: s.through_48k,
    };
    mixer.input_mute(release(s, 0), Some(0)).unwrap();
    let mut levels = Levels::default();
    levels.system.percent = 55;
    mixer.set(0, levels).unwrap();
    let s = step(1, false);
    assert_eq!(s.last.unwrap().outcome, Outcome::Cancelled);
    assert!(s.locks().holds(Input::Both));
    mixer.input_mute(release(s, 1), Some(0)).unwrap();
    let s = step(2, true);
    assert_eq!(s.last.unwrap().outcome, Outcome::Cancelled);
    mixer.input_mute(release(s, 1), Some(0)).unwrap();
    mixer.state.lock().unwrap().mutes.release = Some(Instant::now() - Duration::from_secs(4));
    let s = step(3, false);
    assert_eq!(s.last.unwrap().outcome, Outcome::Cancelled);
    mixer.input_mute(release(s, 1), Some(0)).unwrap();
    let s = step(4, false);
    assert_eq!(s.last.unwrap().outcome, Outcome::Released);
    assert!(!s.locks().microphone && s.locks().system);
    assert_eq!(mixer.snapshot()["levels"]["system"]["percent"], 55);
}

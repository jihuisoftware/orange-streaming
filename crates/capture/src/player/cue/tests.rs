use super::super::{Frames, SAMPLES, Transport, tests::track};
use super::*;
use std::sync::Arc;

fn staged() -> Cue {
    let mut player = track(false);
    assert!(player.poll().unwrap());
    assert!(player.poll().unwrap());
    Cue {
        player,
        layer: 1,
        position: 1920,
        duration: 2500,
        file_duration: 2500,
    }
}

#[test]
fn media_cue_holds_the_exact_first_block_and_keeps_live_routes() {
    let mut live = track(true);
    live.clip.audio.percent = 50;
    live.clip.sends.recording = false;
    let mut players = Players::default();
    players.0.insert(1, live);
    let mut frames = Frames::default();
    let mut audio = [[0; SAMPLES]; 3];
    players.sample_outputs(0, &mut frames, &mut audio, None, 40);
    let mut cue = staged();
    assert!(cue.ready().unwrap() && cue.ready().unwrap());
    cue.activate(&mut players, true).unwrap();
    players.sample_outputs(1920, &mut frames, &mut audio, None, 0);
    assert_eq!(players.displayed_sample(1), Some(1920));
    assert!(players.statuses()[0].paused);
    assert_eq!(audio, [[0; SAMPLES]; 3]);
    players.control(1, Transport::Play);
    players.sample_outputs(3840, &mut frames, &mut audio, None, 0);
    assert_eq!(players.displayed_sample(1), Some(1920));
    assert_eq!(audio, [[10; SAMPLES], [0; SAMPLES], [10; SAMPLES]]);
    assert!(players.statuses()[0].repeat);
}

#[test]
fn media_cue_rejects_bad_preroll_and_mismatched_sources_before_replacement() {
    let mut players = Players::default();
    players.0.insert(1, track(false));
    let decoder = players.0[&1].requests.clone();
    for bad in 0..6 {
        let mut cue = staged();
        match bad {
            0 => cue.position += 1,
            1 => cue.file_duration += 1,
            2 => cue.player.current.as_mut().unwrap().frame = None,
            3 => cue.player.clip.file.digest = "a".repeat(64),
            4 => cue.player.samples = 1600,
            _ => cue.player.current.as_mut().unwrap().run = 1,
        }
        assert!(cue.activate(&mut players, false).is_err());
        assert!(Arc::ptr_eq(&players.0[&1].requests, &decoder));
    }
}

#[test]
fn media_cue_cancel_does_not_wait_for_a_slow_decoder_or_permit_a_second_one() {
    let cue = staged();
    let thread_handle = cue.player.requests.clone();
    let pending = cue.retirement();
    drop(cue);
    assert!(pending.busy());
    assert_eq!(thread_handle.latest(), None);
    drop(thread_handle);
    assert!(!pending.busy());
}

use super::*;
mod operator;
mod retime;
mod timing;
use orange_program::scene::{Input, transition::Effect};

fn current() -> Switcher {
    let s = Switcher::default();
    s.advance_auto(1920, Some(4), 0);
    s.published(&Scene::new(1, "live".into()), 1920);
    s
}
#[test]
fn keyword_replies_yield_to_pending_scene_changes_and_playlists() {
    let s = current();
    assert!(s.keyword_ready(0));
    assert!(!s.keyword_ready(1));
    s.start_playlist(list(1, 0)).unwrap();
    assert!(!s.keyword_ready(0));
}

fn entry(id: u32) -> Item {
    Item {
        scene: Scene::new(id, format!("private-{id}")),
        captures: Bindings::new(),
        cue: None,
        media_fade: None,
        hold: Hold::Seconds { seconds: 1 },
        transition: Transition::default(),
    }
}
fn list(rounds: u32, prior: u64) -> Request {
    Request {
        start_at: None,
        fade_revision: None,
        expected: 0,
        gate: 4,
        prior,
        automatic: 0,
        rounds,
        finish_after: None,
        items: vec![entry(2), entry(3)],
        card_epoch: None,
        cards: vec![],
        prepared: vec![],
        narration: None,
        book: Default::default(),
    }
}
fn snapshot(s: &Switcher) -> Value {
    s.status()["playlist"].clone()
}
fn revision(s: &Switcher) -> u64 {
    snapshot(s)["event"]["revision"].as_u64().unwrap()
}
fn prepare(s: &Switcher, job: &Job) -> Box<Prepared> {
    s.load_assets(job.items[job.index].scene.clone()).unwrap()
}
fn loaded(s: &Switcher) {
    let job = s.job().unwrap();
    s.install(&job, Some(4), Some(prepare(s, &job)));
}
fn tick(s: &Switcher, sample: u64) -> Option<Prepared> {
    s.advance_auto(sample, Some(4), 0);
    s.begin_frame(sample)
}
fn apply(s: &Switcher, sample: u64, id: u32) {
    let next = tick(s, sample).unwrap();
    assert_eq!(next.scene.id, id);
    assert!(s.published(&next.scene, sample).is_some());
}

fn finish_list(rounds: u32) -> Request {
    let mut q = list(rounds, 0);
    q.finish_after = Some(q.items.last().unwrap().hold);
    q
}

#[test]
fn slideshow_end_requires_matching_duration_and_rejects_short_or_looping_sources() {
    use orange_program::scene::slideshow::{End, Show, Slide};
    let mut q = list(1, 0);
    let mut show = Show {
        slides: vec![Slide {
            digest: "a".repeat(64),
            duration_ms: 1000,
        }],
        end: End::Loop,
        ..Default::default()
    };
    q.items[0]
        .scene
        .add(Input::Slideshow { show: show.clone() })
        .unwrap();
    q.items[0].hold = Hold::SlideshowEnd {
        layer: 1,
        duration_ms: 1000,
    };
    assert!(q.validate(None).is_err());
    show.end = End::Hide;
    q.items[0].scene.layers[0].input = Input::Slideshow { show };
    q.items[0].transition = Transition {
        effect: Effect::Dissolve,
        duration_ms: 1000,
    };
    assert!(q.validate(None).is_err());
    q.items[0].transition.duration_ms = 400;
    q.validate(None).unwrap();
    q.items[0].hold = Hold::SlideshowEnd {
        layer: 1,
        duration_ms: 1100,
    };
    assert!(q.validate(None).is_err());
}
#[test]
fn timer_hold_rejects_wrong_duration_short_tracks_and_cues_after_expiry() {
    let mut q = list(1, 0);
    let mut t = orange_program::scene::timer::Timer {
        countdown: Some(2),
        ..Default::default()
    };
    q.items[0]
        .scene
        .add(Input::Timer { timer: t.clone() })
        .unwrap();
    q.items[0].hold = Hold::Countdown {
        layer: 1,
        seconds: 3,
    };
    assert!(q.validate(None).is_err());
    q.items[0].hold = Hold::Countdown {
        layer: 1,
        seconds: 2,
    };
    q.items[0].transition = Transition {
        effect: Effect::Dissolve,
        duration_ms: 2000,
    };
    assert!(q.validate(None).is_err());
    q.items[0].transition.duration_ms = 1000;
    q.validate(None).unwrap();
    let item = &q.items[0];
    let fits = orange_program::scene::playlist::delay_fits;
    assert!(fits(0, item.hold, item.transition, false));
    assert!(!fits(1, item.hold, item.transition, false));
    t.countdown = None;
    q.items[0].scene.layers[0].input = Input::Timer { timer: t };
    assert!(q.validate(None).is_err());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn timer_counts_during_the_incoming_transition_and_a_paused_final_hold() {
    let s = current();
    let mut q = list(1, 0);
    q.items.truncate(1);
    q.items[0]
        .scene
        .add(Input::Timer {
            timer: orange_program::scene::timer::Timer {
                countdown: Some(2),
                ..Default::default()
            },
        })
        .unwrap();
    q.items[0].hold = Hold::Countdown {
        layer: 1,
        seconds: 2,
    };
    q.items[0].transition = Transition {
        effect: Effect::Dissolve,
        duration_ms: 400,
    };
    q.finish_after = Some(q.items[0].hold);
    q.validate(None).unwrap();
    let id = s.start_playlist(q).unwrap();
    loaded(&s);
    let start = 3840;
    let next = tick(&s, start).unwrap();
    assert!(s.published(&next.scene, start).is_none());
    assert!(!s.advance_auto(start + 19200, Some(4), 0));
    s.published(&next.scene, start + 19200).unwrap();
    assert_eq!(snapshot(&s)["remaining_ms"], 1600);
    s.control_playlist(id, revision(&s), Operation::Pause, Some(4))
        .unwrap();
    assert!(!s.advance_auto(start + 144000, Some(4), 0));
    assert_eq!(snapshot(&s)["remaining_ms"], 0);
    assert_eq!(s.status()["countdowns"][0]["remaining_ms"], 0);
    s.control_playlist(id, revision(&s), Operation::Resume, Some(4))
        .unwrap();
    assert!(s.advance_auto(start + 145920, Some(4), 0));
    assert_eq!(snapshot(&s)["event"]["phase"], "stopping");
}

#[test]
fn auto_stop_requires_a_finite_run_and_matching_last_hold() {
    let mut request = finish_list(0);
    assert!(request.validate(None).is_err());
    assert!(current().start_playlist(request).is_err());
    let mut changed = finish_list(1);
    changed.items[1].hold = Hold::Seconds { seconds: 2 };
    assert!(changed.validate(None).is_err());
    let mut late = linked_request();
    late.items[1].cue.as_mut().unwrap().delay_seconds = 5;
    late.finish_after = Some(late.items[1].hold);
    assert!(late.validate(None).is_err());
    let mut valid = finish_list(3);
    valid.validate(None).unwrap();
}

#[test]
fn last_hold_begins_after_the_final_transition_and_pause_freezes_remaining_time() {
    let s = current();
    let mut q = finish_list(2);
    q.items[1].transition = Transition {
        effect: Effect::Dissolve,
        duration_ms: 400,
    };
    let run = s.start_playlist(q).unwrap();
    loaded(&s);
    apply(&s, 3840, 2);
    let mut at = 3840;
    for round in 1..=2 {
        loaded(&s);
        at += 48000;
        let next = tick(&s, at).unwrap();
        assert!(s.published(&next.scene, at).is_none());
        at += 19200;
        assert!(!s.advance_auto(at, Some(4), 0));
        s.published(&next.scene, at).unwrap();
        if round == 1 {
            assert_eq!(snapshot(&s)["final_hold"], false);
            loaded(&s);
            at += 48000;
            apply(&s, at, 2);
        }
    }
    assert_eq!(snapshot(&s)["event"]["phase"], "final_hold");
    assert_eq!(snapshot(&s)["remaining_ms"], 1000);
    assert!(s.job().is_none());
    assert!(
        s.control_playlist(run, revision(&s), Operation::Next, Some(4))
            .is_err()
    );
    assert!(!s.advance_auto(at + 19200, Some(4), 0));
    s.control_playlist(run, revision(&s), Operation::Pause, Some(4))
        .unwrap();
    at += 192000;
    assert!(!s.advance_auto(at, Some(4), 0));
    assert_eq!(snapshot(&s)["remaining_ms"], 600);
    s.control_playlist(run, revision(&s), Operation::Resume, Some(4))
        .unwrap();
    assert!(!s.advance_auto(at + 26880, Some(4), 0));
    assert!(s.advance_auto(at + 28800, Some(4), 0));
    let end: Event = serde_json::from_value(snapshot(&s)["event"].clone()).unwrap();
    assert!(end.valid());
    assert_eq!((end.phase, end.sample_48k), (Phase::Stopping, at + 28800));
    let mut restart = list(1, end.revision);
    restart.expected = end.version;
    assert!(s.start_playlist(restart).is_err());
    assert!(
        s.control_playlist(run, end.revision, Operation::KeepLive, Some(4))
            .is_err()
    );
    s.finish_auto();
    assert_eq!(snapshot(&s)["event"]["phase"], "stopping");
}

#[test]
fn keeping_live_cannot_affect_a_different_run_and_never_ends_outputs() {
    for during_final in [true, false] {
        let s = current();
        let id = s.start_playlist(finish_list(1)).unwrap();
        loaded(&s);
        apply(&s, 3840, 2);
        loaded(&s);
        if during_final {
            apply(&s, 51840, 3)
        }
        assert!(
            s.control_playlist(id + 1, id, Operation::KeepLive, Some(4))
                .is_err()
        );
        s.control_playlist(id, id, Operation::KeepLive, Some(4))
            .unwrap();
        if !during_final {
            assert!(snapshot(&s)["event"]["finish_after"].is_null());
            apply(&s, 51840, 3);
        }
        assert_eq!(snapshot(&s)["event"]["phase"], "complete");
        assert!(!s.advance_auto(480000, Some(4), 0));
        assert_eq!(s.status()["id"], 3);
        let mut restart = list(1, revision(&s));
        restart.expected = 2;
        assert!(s.start_playlist(restart).is_ok());
    }
}

#[test]
fn final_hold_cannot_stop_after_cover_cancellation_or_a_competing_end() {
    for (reason, code) in [("covered", 0), ("cancelled", 1), ("ended", 2)] {
        let s = current();
        let mut q = finish_list(1);
        q.items.truncate(1);
        let id = s.start_playlist(q).unwrap();
        loaded(&s);
        apply(&s, 3840, 2);
        assert_eq!(snapshot(&s)["final_hold"], true);
        match code {
            0 => assert!(!s.advance_auto(51840, None, 0)),
            1 => s.control_playlist(id, id, Operation::Stop, None).unwrap(),
            _ => s.finish_auto(),
        }
        assert_eq!(snapshot(&s)["event"]["phase"], reason);
        assert!(!s.advance_auto(480000, Some(4), 0));
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[tokio::test]
async fn final_hold_drains_started_card_narration_before_stopping() {
    let s = current();
    let mut q = rendered().await;
    q.items.truncate(1);
    q.items[0].hold = Hold::Seconds { seconds: 2 };
    q.finish_after = Some(q.items[0].hold);
    q.book = speech::Library::fixture();
    s.start_playlist(q).unwrap();
    loaded(&s);
    apply(&s, 3840, 2);
    let start = 3840 + 48000;
    let mut pcm = [0i16; 1920];
    for i in 0..108 {
        let at = start + i * 1920;
        assert!(!s.advance_auto(at, Some(4), 0));
        pcm.fill(0);
        assert!(
            s.linked_frame(at, Some(4), false, Some(&mut pcm), 70)
                .is_some()
        );
    }
    assert!(snapshot(&s)["card"]["reading"].is_null());
    assert!(s.advance_auto(start + 108 * 1920, Some(4), 0));
}

#[test]
fn copies_are_bounded_before_loading_and_invalid_sources_fail_closed() {
    let mut request = list(1, 0);
    request.validate(None).unwrap();
    request.items.clear();
    assert!(request.validate(None).is_err());
    request.items = (0..=MAX_SCENES).map(|_| entry(1)).collect();
    assert!(request.validate(None).is_err());
    let mut request = list(0, 0);
    request.items[0].hold = Hold::MediaEnd { layer: 1 };
    assert!(request.validate(None).is_err());
    let mut request = list(0, 0);
    request.items[0]
        .scene
        .add(Input::Capture {
            source: orange_program::scene::capture::Kind::Window,
            standby_on_loss: false,
            stretch: true,
            target: None,
        })
        .unwrap();
    assert!(request.validate(None).is_err());
    let mut request = list(1, 0);
    request.items[0]
        .scene
        .add(Input::Avatar {
            digest: "f".repeat(64),
        })
        .unwrap();
    assert!(request.validate(Some(&"a".repeat(64))).is_err());
}

#[test]
fn a_round_is_counted_only_after_the_final_transition_and_a_late_load_keeps_the_current_scene() {
    let s = current();
    let mut request = list(2, 0);
    request.items[1].transition = Transition {
        effect: Effect::Dissolve,
        duration_ms: 400,
    };
    s.start_playlist(request).unwrap();
    assert!(s.start_playlist(list(1, 0)).is_err());
    assert!(s.reserve_preload("f".repeat(32), 0, 4).is_err());
    assert!(
        s.request(0, Scene::new(9, "manual".into()), Transition::default())
            .is_err()
    );
    assert!(tick(&s, 3840).is_none());
    loaded(&s);
    apply(&s, 5760, 2);
    let mut now = 5760;
    for round in 1..=2 {
        assert_eq!(snapshot(&s)["event"]["round"], round);
        assert_eq!(snapshot(&s)["event"]["index"], 2);
        // Already past the nominal deadline, no implicit blank or skip.
        now += 49920;
        assert!(tick(&s, now).is_none());
        assert_eq!(s.status()["id"], 2);
        loaded(&s);
        now += 1920;
        let transition = tick(&s, now).unwrap();
        assert_eq!(transition.scene.id, 3);
        assert!(s.published(&transition.scene, now).is_none());
        assert_eq!(snapshot(&s)["taking"], true);
        assert!(s.job().is_none());
        now += 19200;
        assert!(tick(&s, now).is_none());
        assert_eq!(s.published(&transition.scene, now), Some(round * 2));
        if round == 1 {
            loaded(&s);
            assert_eq!(snapshot(&s)["event"]["round"], 2);
            assert_eq!(snapshot(&s)["remaining_ms"], 1000);
            assert!(tick(&s, now + 46080).is_none());
            now += 48000;
            apply(&s, now, 2);
        }
    }
    assert_eq!(snapshot(&s)["event"]["phase"], "complete");
    assert_eq!(snapshot(&s)["active"], false);
    assert!(s.job().is_none());
    assert_eq!(s.status()["version"], 4);
}

#[test]
fn pause_moves_only_the_deadline_and_repeated_next_cannot_skip_an_item() {
    let s = current();
    let id = s.start_playlist(list(0, 0)).unwrap();
    loaded(&s);
    apply(&s, 3840, 2);
    loaded(&s);
    tick(&s, 3840 + 19200);
    let rev = revision(&s);
    s.control_playlist(id, rev, Operation::Pause, Some(4))
        .unwrap();
    let resume = 3840 + 19200 + 480000;
    assert!(tick(&s, resume).is_none());
    assert_eq!(snapshot(&s)["remaining_ms"], 600);
    assert!(
        s.control_playlist(id, rev, Operation::Resume, Some(4))
            .is_err()
    );
    s.control_playlist(id, revision(&s), Operation::Resume, Some(4))
        .unwrap();
    assert!(tick(&s, resume + 26880).is_none());
    apply(&s, resume + 28800, 3);
    loaded(&s);
    let rev = revision(&s);
    s.control_playlist(id, rev, Operation::Next, Some(4))
        .unwrap();
    assert!(
        s.control_playlist(id, rev, Operation::Next, Some(4))
            .is_err()
    );
    apply(&s, resume + 30720, 2);
    loaded(&s);
    assert!(
        s.control_playlist(id, rev, Operation::Next, Some(4))
            .is_err()
    );
    assert!(tick(&s, resume + 32640).is_none());
    s.control_playlist(id, rev, Operation::Stop, None).unwrap();
    assert_eq!(snapshot(&s)["event"]["phase"], "cancelled");
    assert_eq!(s.status()["id"], 2);
}

#[test]
fn aborted_jobs_never_arm_a_new_run_even_with_identical_content() {
    let s = current();
    let old = s.start_playlist(list(1, 0)).unwrap();
    let job = s.job().unwrap();
    s.control_playlist(old, old, Operation::Stop, None).unwrap();
    let fresh = s.start_playlist(list(1, revision(&s))).unwrap();
    assert_ne!(old, fresh);
    assert!(s.control_playlist(old, old, Operation::Stop, None).is_err());
    s.install(&job, Some(4), Some(prepare(&s, &job)));
    assert_eq!(snapshot(&s)["ready"], false);
    let after = s.job().unwrap();
    s.advance_auto(3840, None, 0);
    s.install(&after, Some(4), Some(prepare(&s, &after)));
    assert_eq!(snapshot(&s)["event"]["phase"], "covered");
    assert!(tick(&s, 96000).is_none());
    assert_eq!(s.status()["id"], 1);
    s.start_playlist(list(1, revision(&s))).unwrap();
    let job = s.job().unwrap();
    s.install(&job, Some(4), None);
    assert_eq!(s.status()["take_failed"], true);
    assert_eq!(snapshot(&s)["event"]["phase"], "failed");
    assert!(tick(&s, 97920).is_none());
    assert_eq!(s.status()["version"], 0);
    s.start_playlist(list(0, revision(&s))).unwrap();
    s.finish_auto();
    assert_eq!(snapshot(&s)["event"]["phase"], "ended");
}

#[test]
fn a_final_media_hold_waits_for_delayed_audio_and_invalid_sources_disarm_it() {
    for failure in ["none", "repeating", "failed"] {
        let s = current();
        let mut request = list(1, 0);
        request.items.truncate(1);
        request.items[0].hold = Hold::MediaEnd { layer: 4 };
        request.finish_after = Some(request.items[0].hold);
        // Use a synthetic transport reading rather than a physical decoder.
        s.start_playlist(request).unwrap();
        loaded(&s);
        apply(&s, 3840, 2);
        let reading: super::super::Playback = serde_json::from_value(json!({
            "layer":4,"format":"wav","peak":0,"position":44160,"duration":44760,
            "paused":true,"finished":false,"loops":0,"buffering":false,
            "audio":{"muted":false,"percent":100},"repeat":false
        }))
        .unwrap();
        {
            let mut state = s.state.lock().unwrap();
            state.media = vec![reading];
            state.media_sample = Some(44160);
        }
        assert!(!s.advance_auto(48000, Some(4), 100));
        assert!(snapshot(&s)["remaining_ms"].is_null());
        {
            let mut state = s.state.lock().unwrap();
            state.media[0].paused = false;
            state.media[0].repeat = failure == "repeating";
            if failure == "failed" {
                state.media[0].error = Some("unavailable".into());
            }
            state.media_sample = Some(48000);
        }
        assert!(!s.advance_auto(49920, Some(4), 100));
        s.state.lock().unwrap().media[0].finished = true;
        assert!(!s.advance_auto(51840, Some(4), 100));
        if failure == "none" {
            assert!(s.advance_auto(53760, Some(4), 100));
        } else {
            assert!(!s.advance_auto(192000, Some(4), 100));
            assert_eq!(snapshot(&s)["event"]["phase"], "source_changed");
        }
    }
}

#[test]
fn playlist_fade_requires_matching_launch_revision_and_valid_lanes() {
    let mut q = list(1, 0);
    q.fade_revision = Some(0);
    assert!(q.validate(None).is_err());
    let mut spec = Spec {
        fade_ms: 700,
        targets: Default::default(),
    };
    q.items[0].media_fade = Some(spec);
    assert!(q.validate(None).is_err());
    spec.targets.recording = Some(101);
    q.items[0].media_fade = Some(spec);
    assert!(q.validate(None).is_err());
    spec.targets.recording = Some(30);
    q.items[0].media_fade = Some(spec);
    q.fade_revision = None;
    assert!(q.validate(None).is_err());
    q.fade_revision = Some(4);
    q.validate(None).unwrap();
}

#[test]
fn playlist_fade_waits_for_the_first_rendered_transition_frame() {
    let s = current();
    let mut q = list(1, 0);
    q.fade_revision = Some(11);
    q.items[0].transition = Transition {
        effect: Effect::Dissolve,
        duration_ms: 400,
    };
    q.items[0].media_fade = Some(Spec {
        fade_ms: 1470,
        targets: orange_program::mix::media_fade::Targets {
            stream: Some(60),
            ..Default::default()
        },
    });
    q.validate(None).unwrap();
    let run = s.start_playlist(q).unwrap();
    assert!(s.playlist_fade(1920).is_none());
    loaded(&s);
    assert_eq!(snapshot(&s)["media_fades"]["prior"], 11);
    assert_eq!(
        snapshot(&s)["media_fades"]["lanes"],
        json!([true, false, false])
    );
    assert!(s.playlist_fade(3840).is_none());
    let scene = tick(&s, 5760).unwrap();
    let cue = s.playlist_fade(5760).unwrap();
    assert_eq!((cue.prior, cue.gate), (11, 4));
    assert_eq!(
        (cue.origin.run, cue.origin.index, cue.origin.scene),
        (run, 1, 2)
    );
    assert!(s.playlist_fade(7680).is_none());
    assert!(s.published(&scene.scene, 5760).is_none());
    assert!(s.published(&scene.scene, 5760 + 19200).is_some());
    assert!(s.playlist_fade(5760 + 19200).is_none());
    assert!(snapshot(&s)["media_fades"]["next"].is_null());
}

fn linked_request() -> Request {
    let mut r = list(1, 0);
    r.card_epoch = Some(0);
    r.cards.push(orange_program::scene::card::Spec {
        text: "private-card".into(),
        seconds: 3,
        ..Default::default()
    });
    for item in &mut r.items {
        item.cue = Some(cue::Cue {
            card: 1,
            delay_seconds: 1,
        });
        item.hold = Hold::Seconds { seconds: 5 };
    }
    r
}

#[test]
fn reject_out_of_range_dangling_or_untimed_cards_before_loading() {
    linked_request().validate(None).unwrap();
    for invalid in [0, 2, 255] {
        let mut r = linked_request();
        r.items[0].cue.as_mut().unwrap().card = invalid;
        assert!(r.validate(None).is_err());
    }
    let mut r = linked_request();
    r.items[0].cue.as_mut().unwrap().delay_seconds = 5;
    assert!(r.validate(None).is_err());
    let mut r = linked_request();
    r.cards[0].seconds = 0;
    assert!(r.validate(None).is_err());
    let mut r = linked_request();
    r.cards.push(r.cards[0].clone());
    assert!(r.validate(None).is_err());
    let mut r = linked_request();
    r.card_epoch = None;
    assert!(r.validate(None).is_err());
    let mut r = linked_request();
    r.items[1].cue.as_mut().unwrap().delay_seconds = 10;
    r.validate(None).unwrap();
    r.rounds = 2;
    assert!(r.validate(None).is_err());
}

#[cfg(any(windows, target_os = "macos"))]
async fn rendered() -> Request {
    let mut r = linked_request();
    r.validate(None).unwrap();
    r.prepared = crate::cards::Controller::default()
        .playlist_images(std::mem::take(&mut r.cards), Default::default())
        .await
        .unwrap();
    r
}
#[cfg(any(windows, target_os = "macos"))]
#[tokio::test]
async fn delay_and_fade_follow_the_paused_programme_and_retire_on_the_next_take() {
    let s = current();
    let run = s.start_playlist(rendered().await).unwrap();
    loaded(&s);
    let start = 3840;
    apply(&s, start, 2);
    loaded(&s);
    let pause = start + 19200;
    tick(&s, pause);
    s.control_playlist(run, revision(&s), Operation::Pause, Some(4))
        .unwrap();
    tick(&s, pause + 480000);
    assert!(s.card_frame(pause + 480000, Some(4), false).is_none());
    assert_eq!(snapshot(&s)["card"]["remaining_ms"], 600);
    s.control_playlist(run, revision(&s), Operation::Resume, Some(4))
        .unwrap();
    let due = start + 480000 + 48000;
    assert!(s.card_frame(due - 1, Some(4), false).is_none());
    tick(&s, due + 1920);
    assert_eq!(
        s.card_frame(due + 1920, Some(4), false).unwrap().elapsed,
        1920
    );
    s.control_playlist(run, revision(&s), Operation::Pause, Some(4))
        .unwrap();
    tick(&s, due + 19200);
    assert_eq!(
        s.card_frame(due + 19200, Some(4), false).unwrap().elapsed,
        1920
    );
    s.control_playlist(run, revision(&s), Operation::Resume, Some(4))
        .unwrap();
    s.control_playlist(run, revision(&s), Operation::Next, Some(4))
        .unwrap();
    apply(&s, due + 21120, 3);
    assert!(s.dismiss_card(run, 1).is_err());
    assert!(s.card_frame(due + 21120, Some(4), false).is_none());
    assert!(s.card_frame(due + 21120 + 48000, Some(4), false).is_some());
    assert!(
        s.card_frame(due + 21120 + 48000 * 4, Some(4), false)
            .is_none()
    );
    assert!(snapshot(&s)["card"].is_null());
}

#[cfg(any(windows, target_os = "macos"))]
#[tokio::test]
async fn override_cover_dismissal_stop_and_background_never_restore_the_old_card() {
    for mode in ["override", "cover", "dismiss", "stop", "background"] {
        let s = current();
        let run = s.start_playlist(rendered().await).unwrap();
        loaded(&s);
        apply(&s, 3840, 2);
        loaded(&s);
        let at = 3840 + 48000;
        tick(&s, at);
        assert!(s.card_frame(at, Some(4), false).is_some());
        match mode {
            "override" => assert!(s.card_frame(at + 1920, Some(4), true).is_none()),
            "cover" => assert!(s.card_frame(at + 1920, None, false).is_none()),
            "dismiss" => s.dismiss_card(run, 1).unwrap(),
            "stop" => s
                .control_playlist(run, revision(&s), Operation::Stop, None)
                .unwrap(),
            "background" => s.detach_cards(),
            _ => unreachable!(),
        }
        assert!(s.card_frame(at + 3840, Some(4), false).is_none());
        assert!(snapshot(&s)["card"].is_null());
        if mode == "background" || mode == "override" {
            let next = 3840 + 5 * 48000;
            apply(&s, next, 3);
            assert_eq!(
                s.card_frame(next + 48000, Some(4), false).is_some(),
                mode == "override"
            );
        }
    }
    let s = current();
    let pending = rendered().await;
    s.detach_cards();
    assert!(s.start_playlist(pending).is_err());
}

#[test]
fn spoken_positions_must_be_linked_unique_in_range_and_match_the_active_host() {
    let make = |items| super::speech::Consent {
        items,
        host_revision: None,
    };
    for invalid in [vec![], vec![0], vec![3], vec![1, 1], vec![2, 1]] {
        let mut r = linked_request();
        r.narration = Some(make(invalid));
        assert!(r.validate(None).is_err());
    }
    let mut r = linked_request();
    r.narration = Some(make(vec![1]));
    r.items[0].cue = None;
    assert!(r.validate(None).is_err());
    r.narration = Some(make(vec![2]));
    r.validate(None).unwrap();
    let actor = "f".repeat(64);
    assert!(r.check_narration(Some(&actor)).is_err());
    r.narration.as_mut().unwrap().host_revision = Some(0);
    assert!(r.check_narration(Some(&actor)).is_err());
    r.items[1]
        .scene
        .add(Input::Avatar {
            digest: actor.clone(),
        })
        .unwrap();
    r.check_narration(Some(&actor)).unwrap();
    assert!(r.check_narration(None).is_err());
}

#[cfg(any(windows, target_os = "macos"))]
#[tokio::test]
async fn late_speech_cannot_revive_a_muted_or_superseded_approval() {
    for op in ["mute", "stop", "detach", "failed"] {
        let s = current();
        let mut r = rendered().await;
        r.narration = Some(super::speech::Consent {
            items: vec![1],
            host_revision: None,
        });
        r.book = super::speech::Library::pending_fixture();
        let run = s.start_playlist(r).unwrap();
        let job = s.job().unwrap();
        assert_eq!(snapshot(&s)["narration"]["preparing"], true);
        assert!(!s.status().to_string().contains("private-card"));
        match op {
            "failed" => {
                assert!(!s.finish_narration(&job, None));
                assert_eq!(snapshot(&s)["event"]["phase"], "narration_failed");
                assert!(tick(&s, 3840).is_none());
                assert_eq!(s.status()["id"], 1);
                continue;
            }
            "detach" => s.detach_cards(),
            "mute" => s.mute_narration(Some(run)).unwrap(),
            "stop" => {
                s.control_playlist(run, revision(&s), Operation::Stop, None)
                    .unwrap();
                let mut fresh = rendered().await;
                fresh.prior = revision(&s);
                s.start_playlist(fresh).unwrap();
            }
            _ => unreachable!(),
        }
        let late = Some(vec![Some(Arc::from(vec![1234i16; 1920])), None]);
        assert_eq!(s.finish_narration(&job, late), op != "stop");
        loaded(&s);
        apply(&s, 3840, 2);
        assert!(snapshot(&s)["narration"].is_null());
        assert!(snapshot(&s)["card"]["reading"].is_null());
    }
}

#[cfg(any(windows, target_os = "macos"))]
async fn speaking() -> (Switcher, u64) {
    let s = current();
    let mut request = rendered().await;
    request.book = super::speech::Library::fixture();
    let run = s.start_playlist(request).unwrap();
    loaded(&s);
    apply(&s, 3840, 2);
    loaded(&s);
    (s, run)
}

#[cfg(any(windows, target_os = "macos"))]
#[tokio::test]
async fn mouth_delay_pause_and_extension_follow_the_card_until_the_last_sample() {
    let (s, run) = speaking().await;
    let start = 3840;
    let due = start + 48000;
    let mut heard = Vec::new();
    let mut voice = [0; 1920];
    for i in 0..118 {
        let at = due + i * 1920;
        assert!(tick(&s, at).is_none(), "unexpected scene cut {i}");
        voice.fill(0);
        let (frame, mouth) = s
            .linked_frame(at, Some(4), false, Some(&mut voice), 70)
            .unwrap();
        assert_eq!(frame.duration, Some(207360));
        if i == 0 {
            assert!(mouth.unwrap() > 0);
            assert!(voice.iter().all(|v| *v == 0));
        }
        if i == 9 {
            s.control_playlist(run, revision(&s), Operation::Pause, Some(4))
                .unwrap();
        }
        if (10..20).contains(&i) {
            assert_eq!(mouth, None);
            assert!(voice.iter().all(|v| *v == 0));
            assert_eq!(frame.elapsed, 9 * 1920);
            if i == 19 {
                s.control_playlist(run, revision(&s), Operation::Resume, Some(4))
                    .unwrap();
            }
        } else {
            heard.extend(voice);
        }
    }
    assert_eq!(heard.len(), 207360);
    assert!(heard[..3360].iter().all(|v| *v == 0));
    assert!(heard[3360..].iter().all(|v| *v == 7000));
    assert!(snapshot(&s)["card"]["reading"].is_null());
    apply(&s, due + 118 * 1920, 3);
    assert!(snapshot(&s)["card"]["reading"].is_object());
    s.mute_narration(Some(run)).unwrap();
    assert!(snapshot(&s)["card"]["reading"].is_null());
    assert!(snapshot(&s)["card"].is_object());
}

#[cfg(any(windows, target_os = "macos"))]
#[tokio::test]
async fn release_audio_on_preemption_mute_and_early_take_without_replaying_old_lines() {
    for op in [
        "busy", "mute", "take", "cover", "detach", "graphic", "dismiss", "stop",
    ] {
        let (s, run) = speaking().await;
        let at = 3840 + 48000;
        tick(&s, at);
        let mut voice = [0; 1920];
        s.linked_frame(at, Some(4), false, Some(&mut voice), 0)
            .unwrap();
        assert_eq!(voice, [7000; 1920]);
        assert!(s.mute_narration(Some(run + 1)).is_err());
        match op {
            "busy" => {
                assert!(
                    s.linked_frame::<1920>(at + 1920, Some(4), false, None, 0)
                        .is_some()
                );
            }
            "mute" => s.mute_narration(Some(run)).unwrap(),
            "take" => {
                s.control_playlist(run, revision(&s), Operation::Next, Some(4))
                    .unwrap();
                apply(&s, at + 1920, 3);
            }
            "cover" => {
                assert!(
                    s.linked_frame(at + 1920, None, false, Some(&mut voice), 0)
                        .is_none()
                );
            }
            "detach" => s.detach_cards(),
            "graphic" => {
                assert!(
                    s.linked_frame(at + 1920, Some(4), true, Some(&mut voice), 0)
                        .is_none()
                );
            }
            "dismiss" => s.dismiss_card(run, 1).unwrap(),
            "stop" => s
                .control_playlist(run, revision(&s), Operation::Stop, None)
                .unwrap(),
            _ => unreachable!(),
        }
        voice.fill(0);
        let graphic = s.linked_frame(at + 3840, Some(4), false, Some(&mut voice), 0);
        assert_eq!(voice, [0; 1920]);
        assert_eq!(graphic.is_some(), matches!(op, "mute" | "busy"));
        if matches!(op, "mute" | "busy" | "detach") {
            apply(&s, 3840 + 5 * 48000, 3);
            assert_eq!(snapshot(&s)["card"]["reading"].is_object(), op == "busy");
        }
    }
}

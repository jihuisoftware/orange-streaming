use super::*;
use orange_program::scene::{Input, transition::Effect};

fn current() -> Switcher {
    let s = Switcher::default();
    s.advance_auto(1920, Some(4), 0);
    s.published(&Scene::new(1, "live".into()), 1920);
    s
}
fn entry(id: u32) -> Item {
    Item {
        scene: Scene::new(id, format!("private-{id}")),
        captures: Bindings::new(),
        cue: None,
        hold: Hold::Seconds { seconds: 1 },
        transition: Transition::default(),
    }
}
fn list(rounds: u32, prior: u64) -> Request {
    Request {
        expected: 0,
        gate: 4,
        prior,
        automatic: 0,
        rounds,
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

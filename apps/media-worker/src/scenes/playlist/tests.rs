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

use super::*;
impl Panel {
    pub(crate) fn reviewed_time(&self) -> Option<u64> {
        self.review.as_ref()?.request.trigger.target_ms()
    }
}
#[test]
fn automatic_mix_review_tracks_memory_and_locks_without_expiring_on_every_sample() {
    use orange_program::mix::{Levels, input_mute, memory};
    let mut panel = Panel::default();
    let mut target = Levels::default();
    target.routes.stream.programme = false;
    let mut s = json!({"session_id":"live","source":"publishing","standby":{"active":false,"pending":false,"revision":7},
        "scene":{"version":4,"pending":false,"media_pending":false,"mix_take":{},
            "preload":{"id":"slot","expected":4,"gate":7,"remaining_ms":12000,"ready":true,"automatic_mix":true}},
        "mix":{"switchable":true,"version":2,"applied_version":2,"levels": Levels::default(),
          "input_mute":input_mute::Status {through_48k: 1920, ..Default::default()},
          "memory":memory::Status{ready:true,revision:5,slots:[None,Some(target)]}}});
    let transition = Transition::default();
    let mut review = panel.plan(&s, "slot", transition).unwrap();
    let choices = Recall::choices(&s, 7);
    assert!(choices[0].is_none());
    assert!(choices[1].unwrap().with_duration(1000).is_none());
    s["mix"]["memory_fade_version"] = 1.into();
    let choices = Recall::choices(&s, 7);
    review.recall = choices[1].unwrap().with_duration(1000);
    assert_eq!(review.recall.unwrap().edit.fade_ms, 1000);
    panel.review = Some(review);
    s["mix"]["input_mute"]["through_48k"] = 3840.into();
    assert!(panel.still_reviewed(&s, "slot", transition));
    for (path, value) in [
        ("/scene/preload/automatic_mix", false.into()),
        ("/mix/memory/revision", 6.into()),
        ("/mix/memory_fade_version", Value::Null),
        ("/mix/input_mute/pending", true.into()),
        ("/mix/memory/slots/1/routes/stream/programme", true.into()),
        ("/mix/applied_version", 1.into()),
        ("/session_id", "other".into()),
    ] {
        let mut changed = s.clone();
        *changed.pointer_mut(path).unwrap() = value;
        assert!(
            !panel.still_reviewed(&changed, "slot", transition),
            "{path}"
        );
    }
}

#[test]
fn timed_review_needs_a_current_session_and_clock_capable_preload() {
    let mut panel = Panel {
        layer: Some(Source::Clock),
        ..Default::default()
    };
    let mut s = json!({"session_id":"live","source":"publishing","standby":{"active":false,"pending":false,"revision":7},
        "scene":{"version":4,"pending":false,"media_pending":false,"preload":{"id":"slot","expected":4,"gate":7,"remaining_ms":12000,"ready":true}}});
    let now = chrono::Local::now();
    panel
        .clock
        .set((now + chrono::Duration::minutes(10)).naive_local());
    assert!(panel.plan(&s, "slot", Transition::default()).is_none());
    s["scene"]["preload"]["clock_take"] = true.into();
    let frozen = panel.plan(&s, "slot", Transition::default()).unwrap();
    assert!(matches!(frozen.request.trigger, Trigger::AtTime { .. }));
    s["scene"]["preload"]["remaining_ms"] = 7000.into();
    assert!(panel.plan(&s, "slot", Transition::default()) == Some(frozen.clone()));
    s["session_id"] = "other".into();
    assert!(panel.plan(&s, "slot", Transition::default()) != Some(frozen));
    panel
        .clock
        .set((now - chrono::Duration::hours(1)).naive_local());
    assert!(panel.plan(&s, "slot", Transition::default()).is_none());
}

#[test]
fn slideshow_end_review_tracks_the_visit_and_transport_revision_only() {
    let panel = Panel {
        layer: Some(Source::Slideshow(3)),
        ..Default::default()
    };
    let mut s = json!({"session_id":"seen","source":"publishing","standby":{"active":false,"pending":false,"revision":7},
        "scene":{"version":4,"pending":false,"media_pending":false,"slideshows":{"end_trigger":true,"revision":2,"pending":false,
            "items":[{"layer":3,"end":"hold","finished":false,"duration_ms":4567,"total_remaining_ms":3500}]},
            "preload":{"id":"slot","expected":4,"gate":7,"remaining_ms":12000,"ready":true}}});
    let plan = |s: &Value| panel.plan(s, "slot", Transition::default());
    let review = plan(&s).unwrap();
    assert_eq!(
        review.request.trigger,
        Trigger::SlideshowEnd {
            layer: 3,
            duration_ms: 4567,
            slides_revision: 2
        }
    );
    s["scene"]["slideshows"]["items"][0]["total_remaining_ms"] = 859.into();
    assert!(plan(&s) == Some(review.clone()));
    for (field, value) in [("pending", true), ("end_trigger", false)] {
        let mut invalid = s.clone();
        invalid["scene"]["slideshows"][field] = value.into();
        assert!(plan(&invalid).is_none());
    }
    for (field, value) in [
        ("finished", json!(true)),
        ("end", json!("loop")),
        ("total_remaining_ms", json!(0)),
    ] {
        let mut invalid = s.clone();
        invalid["scene"]["slideshows"]["items"][0][field] = value;
        assert!(plan(&invalid).is_none());
    }
    s["scene"]["slideshows"]["revision"] = 3.into();
    assert!(plan(&s) != Some(review));
}

#[test]
fn approval_is_bound_to_a_live_countdown_but_survives_progress() {
    let panel = Panel {
        layer: Some(Source::Countdown(3, 30)),
        ..Default::default()
    };
    let mut s = json!({"session_id":"seen","source":"publishing",
        "standby":{"active":false,"pending":false,"revision":7},
        "scene":{"version":4,"pending":false,"media_pending":false,
            "countdowns":[{"layer":3,"seconds":30,"remaining_ms":15000}],
            "preload":{"id":"slot","expected":4,"gate":7,"remaining_ms":12000,"ready":true}}});
    let plan = |s: &Value| panel.plan(s, "slot", Transition::default());
    let frozen = plan(&s).unwrap();
    assert_eq!(
        frozen.request.trigger,
        Trigger::Countdown {
            timer_revision: 0,
            layer: 3,
            seconds: 30
        }
    );
    s["scene"]["countdowns"][0]["remaining_ms"] = 1100.into();
    assert!(plan(&s) == Some(frozen.clone()));
    let mut changed = s.clone();
    changed["scene"]["timers"] = json!({"revision":1,"pending":true});
    assert!(plan(&changed).is_none());
    changed["scene"]["timers"]["pending"] = false.into();
    assert!(plan(&changed) != Some(frozen));
    for (field, value) in [("seconds", 20), ("layer", 2), ("remaining_ms", 0)] {
        let mut changed = s.clone();
        changed["scene"]["countdowns"][0][field] = value.into();
        assert!(plan(&changed).is_none());
    }
    s["scene"]["countdowns"] = Value::Null;
    assert!(plan(&s).is_none());
}

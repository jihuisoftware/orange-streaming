use super::super::{Desk, collector::Feed};
use super::*;
use orange_youtube::Event;
use tokio::sync::mpsc;

pub(super) fn connect(desk: &mut Desk, target: usize) -> mpsc::Sender<super::super::Update> {
    let (tx, rx) = mpsc::channel(16);
    let source = desk.sources.get_mut(&target).unwrap();
    source.video = format!("synthetic-room-{target}");
    source.start = now() - 1;
    source.connect(Feed::new(rx).0);
    source.inbox.apply(
        vec![Event::Text {
            id: "fixture-id".into(),
            author_id: "fixture-author".into(),
            author: "private-name".into(),
            text: "private-question".into(),
            at: chrono::Utc::now(),
        }],
        source.start,
        now(),
    );
    tx
}
pub(super) fn synthetic() -> Value {
    json!({"session_id":"fixture","source":"publishing","mode":"scene",
        "programme":{"profile":{"resolution":"p720"}},
        "card":{"revision":2,"now_ms":2350},
        "scene":{"version":6,"pending":false},
        "standby":{"active":false,"pending":false,"revision":3},
        "destinations":[{"destination":"target-1","enabled":true,"state":"sending","connection":22,"progress_age_ms":44},
        {"destination":"target-2","enabled":true,"state":"sending","connection":23,"progress_age_ms":27}]})
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn no_nickname_or_unapproved_text_and_no_lease_for_a_stale_destination() {
    use crate::production::{Destination, Platform};
    let targets = [Platform::Youtube, Platform::Twitch].map(|platform| Destination {
        platform,
        ..Default::default()
    });
    let mut desk = Desk::new(&targets, 0);
    let _one = connect(&mut desk, 1);
    let _two = connect(&mut desk, 2);
    let mut s = synthetic();
    let card = &mut desk.cards;
    let row = RowId {
        target: 1,
        serial: 0,
    };
    card.select(&desk.sources, &s, row).unwrap();
    let draft = card.draft.as_mut().unwrap();
    assert!(draft.command(&desk.sources, &s, "a").is_err());
    draft.spec.text = "Which colour?".into();
    let ctx = egui::Context::default();
    draft.review(&ctx, &s).unwrap();
    s["card"]["narrator"] = "system".into();
    s["card"]["read_aloud_version"] = 1.into();
    draft.preview.as_mut().unwrap().read_aloud = true;
    assert!(draft.command(&desk.sources, &s, "a").is_err());
    draft.preview.as_mut().unwrap().read_aloud = false;
    for (path, key, value) in [
        ("scene", "version", json!(7)),
        ("scene", "pending", json!(true)),
        ("card", "revision", json!(3)),
        ("standby", "revision", json!(5)),
        ("standby", "active", json!(true)),
    ] {
        let mut changed = s.clone();
        changed[path][key] = value;
        assert!(draft.command(&desk.sources, &changed, "a").is_err());
    }
    let mut reconnected = s.clone();
    reconnected["destinations"][0]["connection"] = 24.into();
    assert!(draft.command(&desk.sources, &reconnected, "a").is_err());
    draft.spec.seconds = 6;
    assert!(draft.command(&desk.sources, &s, "a").is_err());
    draft.review(&ctx, &s).unwrap();
    assert!(card.submit(&desk.sources, &s, |_| false).is_err());
    let mut sent = Value::Null;
    card.submit(&desk.sources, &s, |v| {
        sent = v;
        true
    })
    .unwrap();
    let wire = sent.to_string();
    assert!(!wire.contains("private-") && !wire.contains("fixture-id"));
    assert_eq!(sent["edit"]["spec"]["text"], "Which colour?");
    assert_eq!(sent["edit"]["origin"], json!({"target":1,"connection":22}));
    assert_eq!(desk.sources[&1].inbox.pending.len(), 1);
    s["card"]["id"] = sent["edit"]["id"].clone();
    s["card"]["revision"] = 3.into();
    let mut actions = vec![];
    desk.sources.get_mut(&2).unwrap().inbox.apply(
        vec![Event::Remove("fixture-id".into())],
        0,
        now(),
    );
    card.tick(&mut desk.sources, &s, |cmd| {
        actions.push(cmd);
        true
    });
    assert_eq!(actions[0]["command"], "renew_card");
    desk.sources.get_mut(&1).unwrap().inbox.choose(0, 1);
    card.tick(&mut desk.sources, &s, |cmd| {
        assert_ne!(cmd["command"], "hide_card");
        true
    });
    desk.sources.get_mut(&1).unwrap().inbox.apply(
        vec![Event::Remove("fixture-id".into())],
        0,
        now(),
    );
    card.tick(&mut desk.sources, &s, |cmd| {
        assert_eq!(cmd["command"], "hide_card");
        false
    });
    card.tick(&mut desk.sources, &s, |cmd| {
        actions.push(cmd);
        true
    });
    assert_eq!(actions[1]["command"], "hide_card");
    assert_eq!(actions[1]["id"], s["card"]["id"]);
    assert!(card.leases.is_empty());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn live_ticker_rechecks_direction_approval_capability_and_source() {
    use crate::production::Platform;
    let mut desk = Desk::from_platforms([(1, Platform::Youtube)], 0);
    let _feed = connect(&mut desk, 1);
    let mut state = synthetic();
    state["card"]["reply_version"] = 1.into();
    let row = RowId {
        target: 1,
        serial: 0,
    };
    desk.cards.reply(&desk.sources, &state, row).unwrap();
    let d = desk.cards.draft.as_mut().unwrap();
    d.spec.text = "Approved answer".into();
    d.direction = Some(Direction::Right);
    let ctx = egui::Context::default();
    assert!(d.review(&ctx, &state).is_err());
    state["card"]["ticker_version"] = 1.into();
    d.review(&ctx, &state).unwrap();
    let message = d.command(&desk.sources, &state, "approved").unwrap();
    assert_eq!(message["edit"]["spec"]["ticker"]["reply"], true);
    assert_eq!(message["edit"]["spec"]["ticker"]["direction"], "right");
    assert!(!message.to_string().contains("private"));
    for direction in [None, Some(Direction::Left)] {
        d.direction = direction;
        assert!(d.command(&desk.sources, &state, "invalid").is_err());
    }
    d.direction = Some(Direction::Right);
    state["card"]["ticker_version"] = Value::Null;
    assert!(d.command(&desk.sources, &state, "old-worker").is_err());
    state["card"]["ticker_version"] = 1.into();
    state["destinations"][0]["connection"] = 23.into();
    assert!(d.command(&desk.sources, &state, "reconnected").is_err());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn visual_reply_sends_only_approved_body_and_marks_only_a_confirmed_start() {
    use crate::production::Platform;
    let mut desk = Desk::from_platforms([(1, Platform::Youtube), (2, Platform::Twitch)], 0);
    let _one = connect(&mut desk, 1);
    let _two = connect(&mut desk, 2);
    let mut s = synthetic();
    let id = RowId {
        target: 2,
        serial: 0,
    };
    assert!(desk.cards.reply(&desk.sources, &s, id).is_err());
    s["card"]["reply_version"] = 1.into();
    desk.cards.reply(&desk.sources, &s, id).unwrap();
    let ctx = egui::Context::default();
    let d = desk.cards.draft.as_mut().unwrap();
    assert_eq!(d.reply_to.as_deref(), Some("private-question"));
    assert!(d.spec.text.is_empty() && d.review(&ctx, &s).is_err());
    let mut item = orange_program::materials::Card {
        approved: false,
        kind: orange_program::materials::Type::Knowledge,
        code: "private-code".into(),
        title: "private-title".into(),
        script: "private-script".into(),
        aliases: "private-alias".into(),
        facts: "Next stop\ncat cafe".into(),
    };
    assert!(!d.material(&item));
    item.approved = true;
    assert!(d.material(&item));
    assert_eq!(d.spec.text, "Next stop cat cafe");
    assert_eq!(d.spec.title, "主播回复");
    d.review(&ctx, &s).unwrap();
    let mut changed = s.clone();
    changed["card"]["reply_version"] = Value::Null;
    assert!(d.command(&desk.sources, &changed, "test").is_err());
    changed = s.clone();
    changed["destinations"][1]["connection"] = 29.into();
    assert!(d.command(&desk.sources, &changed, "test").is_err());
    d.spec.text.push('!');
    assert!(d.command(&desk.sources, &s, "test").is_err());
    d.review(&ctx, &s).unwrap();
    let mut sent = Value::Null;
    desk.cards
        .submit(&desk.sources, &s, |cmd| {
            sent = cmd;
            true
        })
        .unwrap();
    assert_eq!(sent["edit"]["origin"], json!({"target":2,"connection":23}));
    assert_eq!(sent["edit"]["spec"]["reply"]["text"], "Next stop cat cafe!");
    assert!(!sent.to_string().contains("private") && !sent.to_string().contains("fixture-"));
    s["card"]["id"] = sent["edit"]["id"].clone();
    s["card"]["origin"] = sent["edit"]["origin"].clone();
    s["card"]["reply"] = true.into();
    desk.poll(&s, false, |cmd| {
        assert_eq!(cmd["command"], "renew_card");
        true
    });
    assert!(!desk.sources[&2].inbox.pending[0].screen_reply);
    s["card"]["start_sample_48k"] = 0.into();
    desk.poll(&s, false, |_| true);
    assert!(desk.sources[&2].inbox.pending[0].screen_reply);
    assert!(!desk.sources[&1].inbox.pending[0].screen_reply);
    assert!(desk.answer.is_none());
    desk.sources.get_mut(&2).unwrap().inbox.apply(
        vec![Event::Remove("fixture-id".into())],
        0,
        now(),
    );
    let mut hides = vec![];
    desk.poll(&s, false, |v| {
        hides.push(v);
        true
    });
    assert_eq!(hides, [json!({"command":"hide_card","id":s["card"]["id"]})]);
}

#[test]
fn visual_reply_draft_is_discarded_on_withdrawal_without_publishing() {
    use crate::production::Platform;
    let mut desk = Desk::from_platforms([(1, Platform::Youtube)], 0);
    let _tx = connect(&mut desk, 1);
    let mut s = synthetic();
    s["card"]["reply_version"] = 1.into();
    desk.cards
        .reply(
            &desk.sources,
            &s,
            RowId {
                target: 1,
                serial: 0,
            },
        )
        .unwrap();
    desk.sources.get_mut(&1).unwrap().inbox.clear();
    desk.poll(&s, false, |_| panic!("unapproved reply must stay local"));
    assert!(!desk.cards.editing());
}

#[test]
fn local_mute_invalidates_an_unpublished_card_without_sending_its_text() {
    use crate::production::Platform;
    let mut desk = Desk::from_platforms([(1, Platform::Youtube)], 0);
    let _tx = connect(&mut desk, 1);
    let s = synthetic();
    let id = RowId {
        target: 1,
        serial: 0,
    };
    desk.cards.select(&desk.sources, &s, id).unwrap();
    desk.begin_mute(id, &s);
    desk.confirm_mute(&s).unwrap();
    desk.poll(&s, false, |_| panic!("no publication command expected"));
    assert!(!desk.cards.editing() && desk.rows().is_empty());
}

#[test]
fn deleted_message_cannot_be_approved_while_the_draft_is_open() {
    use crate::production::{Destination, Platform};
    let mut desk = Desk::new(
        &[Destination {
            platform: Platform::Youtube,
            ..Default::default()
        }],
        0,
    );
    let _tx = connect(&mut desk, 1);
    let s = synthetic();
    desk.cards
        .select(
            &desk.sources,
            &s,
            RowId {
                target: 1,
                serial: 0,
            },
        )
        .unwrap();
    desk.sources.get_mut(&1).unwrap().inbox.clear();
    desk.poll(&s, false, |_| panic!("draft has no pending command"));
    assert!(desk.cards.draft.is_none());
}

#[cfg(any(windows, target_os = "macos"))]
pub(super) mod output;

#[test]
fn only_approved_material_enters_a_manual_draft_and_long_copy_requires_editing() {
    let item = orange_program::materials::Card {
        code: "private-code".into(),
        aliases: "private-alias".into(),
        script: "private-notes".into(),
        title: "Test mug".into(),
        facts: "Available in\norange".into(),
        kind: orange_program::materials::Type::Product,
        approved: false,
    };
    let mut draft = Draft::new(Spec::default(), None);
    assert!(!draft.material(&item));
    assert!(draft.spec.text.is_empty());
    let item = orange_program::materials::Card {
        approved: true,
        ..item
    };
    assert!(draft.material(&item));
    assert_eq!(draft.spec.text, "Available in orange");
    assert!(!json!(draft.spec).to_string().contains("private-"));
    assert!(draft.material(&orange_program::materials::Card {
        facts: "a".repeat(73),
        ..item.clone()
    }));
    assert!(draft.spec.validate(None).is_err());
    draft.pin = Some(Pin {
        row: RowId {
            target: 1,
            serial: 0,
        },
        link: 20,
    });
    assert!(!draft.material(&item));
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn live_announcement_requires_new_narration_consent_after_every_review() {
    let mut s = synthetic();
    s["card"]["narrator"] = "system".into();
    s["card"]["read_aloud_version"] = 1.into();
    s["card"]["ticker_version"] = 1.into();
    let ctx = egui::Context::default();
    let mut d = Draft::new(
        Spec {
            text: "请注意".into(),
            ..Default::default()
        },
        None,
    );
    let sources = Sources::new();
    d.direction = Some(Direction::Left);
    d.review(&ctx, &s).unwrap();
    d.preview.as_mut().unwrap().read_aloud = true;
    let cmd = d.command(&sources, &s, "id").unwrap();
    assert_eq!(cmd["edit"]["read_aloud"], json!([1]));
    assert_eq!(cmd["edit"]["spec"]["ticker"]["direction"], "left");
    assert!(d.command(&sources, &synthetic(), "id").is_err());
    s["card"]["narrator"] = "host".into();
    assert!(d.command(&sources, &s, "id").is_err());
    d.review(&ctx, &s).unwrap();
    assert!(
        d.command(&sources, &s, "id").unwrap()["edit"]
            .get("read_aloud")
            .is_none()
    );
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn manual_review_binds_both_images_and_rejects_a_changed_session() {
    let ctx = egui::Context::default();
    let mut s = synthetic();
    let mut panel = Panel {
        draft: Some(Draft::new(
            Spec {
                text: "A manual note".into(),
                seconds: 0,
                ..Default::default()
            },
            None,
        )),
        ..Default::default()
    };
    let mut sources = Sources::new();
    let draft = panel.draft.as_mut().unwrap();
    draft.review(&ctx, &s).unwrap();
    let review = draft.preview.as_ref().unwrap();
    assert_eq!(review.textures.len(), 2);
    for (_, bounds) in &review.textures {
        assert!(bounds.min.x > 0.07 && bounds.max.x < 0.94 && bounds.max.y < 0.75);
    }
    let cmd = draft.command(&sources, &s, "request").unwrap();
    assert!(cmd["edit"]["origin"].is_null());
    assert_eq!(cmd["edit"]["spec"]["seconds"], 0);
    s["session_id"] = "another-session".into();
    assert!(draft.command(&sources, &s, "request").is_err());
    panel.tick(&mut sources, &s, |_| {
        panic!("manual draft cannot publish itself")
    });
    assert!(panel.draft.as_ref().unwrap().preview.is_none());
    panel.release();
    assert!(!panel.editing());
}

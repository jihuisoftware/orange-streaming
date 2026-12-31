use super::*;
use crate::production::playlist::CardLibrary;
use orange_program::scene::card::deck::Deck;

pub(super) fn fixture() -> Deck {
    Deck::from_json(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/templates/PetStreetAnswers.orange-cards"
    )))
    .unwrap()
}

fn linked() -> (Desk, Value, [Sender<Update>; 2], CardLibrary) {
    let (mut d, mut s, feeds) = live();
    let mut cards = CardLibrary::default();
    cards.update(&fixture().cards);
    for (slot, (key, _)) in d.polls.form.cards.0.iter_mut().zip(cards.rows()) {
        *slot = Some(super::super::followup::Key(*key));
    }
    start(&mut d, &mut s);
    d.polls.form.cards = Default::default();
    s["card"] = json!({"poll_version":1,"poll_continuations":true,"revision":4,"last":"expired","now_ms":6000,"deck_version":1,"deck_tickers":true});
    (d, s, feeds, cards)
}

fn close(d: &mut Desk, s: &Value) {
    d.poll(s, false, |_| true);
    let r = d.polls.round.as_mut().unwrap();
    assert!(matches!(r.phase, Phase::Draining(_)));
    r.phase = Phase::Draining(Instant::now() - DRAIN);
    d.poll(s, false, |_| true);
    assert_eq!(d.polls.round.as_ref().unwrap().phase, Phase::Closed);
}

#[test]
fn poll_followup_requires_a_closed_unique_lead_and_preserves_runoff_links() {
    let (mut d, mut s, feeds, cards) = linked();
    let ctx = egui::Context::default();
    assert!(
        d.polls
            .preview_followup(&ctx, &d.sources, &s, &cards)
            .is_err()
    );
    feeds[0]
        .try_send(page(vec![vote("one", "a", "2"), vote("two", "b", "4")]))
        .unwrap();
    close(&mut d, &s);
    assert_eq!(d.polls.round.as_ref().unwrap().totals, [0, 1, 0, 1]);
    assert!(
        d.polls
            .preview_followup(&ctx, &d.sources, &s, &cards)
            .is_err()
    );
    d.polls
        .prepare_review(&ctx, &d.sources, &s, Some(Next::Runoff))
        .unwrap();
    let mut id = Value::Null;
    d.polls
        .submit(&d.sources, &s, |cmd| {
            id = cmd["edit"]["id"].clone();
            let text = cmd.to_string();
            assert!(!text.contains("小红球") && !text.contains("card_sha256"));
            true
        })
        .unwrap();
    let expired = s["card"].clone();
    s["card"] = json!({"revision":5,"start_sample_48k":96000,"remaining_ms":29000,"id":id,"poll_version":1,"now_ms":7500});
    d.poll(&s, false, |_| true);
    feeds[1]
        .try_send(Update::Twitch(Notice::Event(vote("lead", "c", "1"))))
        .unwrap();
    s["card"] = expired;
    s["card"]["revision"] = 6.into();
    close(&mut d, &s);
    let counts = d.polls.round.as_ref().unwrap().totals.clone();
    assert_eq!(counts, [1, 0]);
    d.polls
        .preview_followup(&ctx, &d.sources, &s, &cards)
        .unwrap();
    assert!(d.polls.reviewing());
    assert!(
        d.polls
            .submit_followup(&d.sources, &s, &cards, |_| false)
            .is_err()
    );
    assert_eq!(d.polls.round.as_ref().unwrap().totals, counts);
    d.polls
        .preview_followup(&ctx, &d.sources, &s, &cards)
        .unwrap();
    let mut sent = Value::Null;
    d.polls
        .submit_followup(&d.sources, &s, &cards, |v| {
            sent = v;
            true
        })
        .unwrap();
    assert_eq!(sent["edit"]["spec"], json!(fixture().cards[1]));
    assert!(sent["edit"]["origin"].is_null());
    for forbidden in [
        "read_aloud",
        "sources",
        "continuation",
        "counts",
        "private",
        "card_sha256",
    ] {
        assert!(!sent.to_string().contains(forbidden));
    }
    assert!(
        d.polls
            .preview_followup(&ctx, &d.sources, &s, &cards)
            .is_err()
    );
    assert_eq!(d.polls.round.as_ref().unwrap().id, id);
}

#[test]
fn poll_followup_rechecks_saved_text_tally_session_scene_and_source_at_approval() {
    let (mut d, s, feeds, mut cards) = linked();
    let ctx = egui::Context::default();
    close(&mut d, &s);
    assert!(
        d.polls
            .preview_followup(&ctx, &d.sources, &s, &cards)
            .is_err()
    );
    d.polls.round.as_mut().unwrap().totals = vec![0, 2, 0, 1];
    for (path, value) in [
        ("/scene/version", json!(30)),
        ("/session_id", json!("new")),
        ("/standby/active", json!(true)),
        ("/card/revision", json!(5)),
        ("/card/deck_tickers", json!(false)),
        ("/destinations/0/connection", json!(44)),
    ] {
        d.polls
            .preview_followup(&ctx, &d.sources, &s, &cards)
            .unwrap();
        let mut changed = s.clone();
        *changed.pointer_mut(path).unwrap() = value;
        assert!(
            d.polls
                .submit_followup(&d.sources, &changed, &cards, |_| panic!("stale approval"))
                .is_err()
        );
        assert!(!d.polls.reviewing());
    }
    d.polls
        .preview_followup(&ctx, &d.sources, &s, &cards)
        .unwrap();
    d.polls.round.as_mut().unwrap().totals[1] += 1;
    assert!(
        d.polls
            .submit_followup(&d.sources, &s, &cards, |_| panic!("stale tally"))
            .is_err()
    );
    d.polls
        .preview_followup(&ctx, &d.sources, &s, &cards)
        .unwrap();
    let mut changed = fixture();
    changed.cards[1].text.push('！');
    cards.update(&changed.cards);
    assert!(
        d.polls
            .submit_followup(&d.sources, &s, &cards, |_| panic!("stale deck"))
            .is_err()
    );
    assert!(
        d.polls
            .preview_followup(&ctx, &d.sources, &s, &cards)
            .is_err()
    );
    drop(feeds);
}

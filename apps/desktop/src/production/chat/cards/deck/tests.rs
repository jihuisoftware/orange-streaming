use super::*;
use orange_program::scene::card::{Accent, Position};
use std::fs;

fn sample() -> Deck {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/templates/PetStreet.orange-cards");
    storage::read(&path).unwrap()
}

#[cfg(any(windows, target_os = "macos"))]
fn state() -> Value {
    json!({"mode":"scene","source":"publishing","session_id":"demo",
        "programme":{"profile":{"resolution":"p720"}},
        "scene":{"version":1,"pending":false},"standby":{"active":false,"pending":false,"revision":2},
        "card":{"deck_version":1,"revision":3,"now_ms":3500}})
}

#[test]
fn portable_example_round_trip_and_room_isolation() {
    let d = sample();
    assert_eq!(d.cards.len(), 4);
    assert_eq!(d.total_seconds(), Some(93));
    assert_eq!(d.cards[1].position, Position::Upper);
    assert_eq!(d.cards[3].accent, Accent::Rose);
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let mut p = Panel::for_room(home);
    assert!(p.deck.cards.is_empty() && !p.dirty());
    p.reset(d.clone());
    assert!(p.dirty());
    p.save(&Output::Studio(None)).unwrap();
    assert!(!p.dirty());
    let next = Panel::for_room(home);
    assert_eq!(next.deck, d);
    assert!(next.review.is_none() && next.pending.is_none());
    assert!(Panel::for_room(&home.join("other")).deck.cards.is_empty());
    let export = home.join("sample.orange-cards");
    p.export(&export).unwrap();
    p.deck.cards[1].text = "New text".into();
    assert!(p.export(&export).is_err());
    assert_eq!(storage::read(&export).unwrap(), d);
    p.revert();
    assert_eq!(p.deck, d);
    p.clear_saved(&Output::Studio(None)).unwrap();
    assert!(p.deck.cards.is_empty() && !p.dirty() && !home.join(storage::FILE).exists());
}

#[test]
fn invalid_and_concurrent_changes_do_not_replace_stored_text() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join(storage::FILE);
    let mut p = Panel::for_room(tmp.path());
    p.reset(sample());
    p.save(&Output::Studio(None)).unwrap();
    let mut other = Panel::for_room(tmp.path());
    other.deck.cards[0].title = "Revised".into();
    other.save(&Output::Studio(None)).unwrap();
    assert!(p.save(&Output::Studio(None)).is_err());
    assert!(p.clear_saved(&Output::Studio(None)).is_err());
    assert_eq!(storage::read(&file).unwrap(), other.deck);
    fs::write(&file, b"bad").unwrap();
    let mut broken = Panel::for_room(tmp.path());
    broken.reset(sample());
    assert!(
        broken.save(&Output::Studio(None)).is_err()
            && broken.clear_saved(&Output::Studio(None)).is_err()
    );
    assert_eq!(fs::read(&file).unwrap(), b"bad");
    fs::write(&file, vec![0u8; storage::MAX_BYTES as usize + 1]).unwrap();
    assert!(storage::read(&file).is_err());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn inspection_never_arms_a_show_and_confirmation_requires_the_same_deck_and_all_pages() {
    let d = sample();
    let s = state();
    let ctx = egui::Context::default();
    let review = |mode| Review::new(&ctx, &d, 2, Resolution::P720, mode, Some(&s)).unwrap();
    let token = "c".repeat(32);
    let offline = review(Mode::Inspect);
    assert!(!offline.ready());
    assert!(offline.command(&d, &s, &token).is_err());
    let one = review(Mode::Single).command(&d, &s, &token).unwrap();
    assert_eq!(one["edit"]["spec"], json!(d.cards[2]));
    assert!(one["edit"]["origin"].is_null());
    let mut r = review(Mode::Rotation);
    assert_eq!(r.index, 0);
    r.page(&ctx, 3).unwrap();
    assert!(r.command(&d, &s, &token).is_err());
    r.page(&ctx, 1).unwrap();
    r.page(&ctx, 2).unwrap();
    let cmd = r.command(&d, &s, &token).unwrap();
    assert_eq!(cmd["edit"]["spec"], json!(d));
    for (part, key, value) in [
        ("card", "revision", json!(8)),
        ("scene", "pending", json!(true)),
        ("scene", "version", json!(7)),
        ("standby", "revision", json!(4)),
        ("card", "deck_version", Value::Null),
    ] {
        let mut other = s.clone();
        other[part][key] = value;
        assert!(r.command(&d, &other, &token).is_err());
    }
    let mut other = s.clone();
    other["session_id"] = "different".into();
    assert!(r.command(&d, &other, &token).is_err());
    let mut edited = d.clone();
    edited.cards.swap(2, 3);
    assert!(r.command(&edited, &s, &token).is_err());
}

#[test]
#[cfg(any(windows, target_os = "macos"))]
fn saved_tickers_preview_both_shapes_and_require_a_capable_worker() {
    use orange_program::scene::ticker::Direction;
    let mut d = sample();
    d.cards[1].scroll = Some(Direction::Left);
    let ctx = egui::Context::default();
    let mut s = state();
    let review =
        |index, mode, s: &Value| Review::new(&ctx, &d, index, Resolution::P720, mode, Some(s));
    assert!(review(0, Mode::Single, &s).is_ok());
    assert!(review(1, Mode::Single, &s).is_err());
    assert!(review(0, Mode::Rotation, &s).is_err());
    let mut preview = review(1, Mode::Inspect, &s).unwrap();
    assert_eq!(
        preview.image.motion.as_ref().unwrap().direction,
        Direction::Left
    );
    preview.page(&ctx, 0).unwrap();
    assert!(preview.image.motion.is_none());
    s["card"]["deck_tickers"] = true.into();
    let single = review(1, Mode::Single, &s).unwrap();
    let token = "b".repeat(32);
    let cmd = single.command(&d, &s, &token).unwrap();
    assert_eq!(cmd["edit"]["spec"]["scroll"], "left");
    assert!(cmd["edit"]["origin"].is_null());
    assert!(single.command(&d, &state(), &token).is_err());
    let mut rotation = review(0, Mode::Rotation, &s).unwrap();
    for i in 1..d.cards.len() {
        rotation.page(&ctx, i).unwrap();
    }
    assert_eq!(
        rotation.command(&d, &s, &token).unwrap()["edit"]["spec"],
        json!(d)
    );
    assert!(rotation.command(&d, &state(), &token).is_err());
    let mut changed = d.clone();
    changed.cards[1].scroll = Some(Direction::Right);
    assert!(rotation.command(&changed, &s, &token).is_err());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn narration_selection_follows_review_pages_and_never_the_saved_deck() {
    let ctx = egui::Context::default();
    let mut s = state();
    s["card"]["narrator"] = "system".into();
    s["card"]["read_aloud_version"] = 1.into();
    let d = sample();
    let review = |mode| Review::new(&ctx, &d, 2, Resolution::P720, mode, Some(&s)).unwrap();
    let mut single = review(Mode::Single);
    single.spoken[2] = true;
    let cmd = single.command(&d, &s, "id").unwrap();
    assert_eq!(cmd["edit"]["read_aloud"], json!([1]));
    assert_eq!(cmd["edit"]["spec"], json!(d.cards[2]));
    let mut r = review(Mode::Rotation);
    r.spoken[0] = true;
    assert!(r.command(&d, &s, "id").is_err());
    for i in [3, 1, 2] {
        r.page(&ctx, i).unwrap();
    }
    r.spoken[2] = true;
    let cmd = r.command(&d, &s, "id").unwrap();
    assert_eq!(cmd["edit"]["read_aloud"], json!([1, 3]));
    assert_eq!(cmd["edit"]["spec"], json!(d));
    assert!(r.command(&d, &state(), "id").is_err());
    assert!(!serde_json::to_string(&d).unwrap().contains("read_aloud"));
    assert!(review(Mode::Rotation).spoken.iter().all(|v| !*v));
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) mod output;

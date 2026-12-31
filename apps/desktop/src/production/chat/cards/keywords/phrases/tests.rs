use super::*;
use std::fs;

fn library() -> CardLibrary {
    let book = orange_program::scene::card::deck::Deck::from_json(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/templates/PetStreetAnswers.orange-cards"
    )))
    .unwrap();
    let mut cards = CardLibrary::default();
    cards.update(&book.cards);
    cards
}

#[test]
fn keyword_sheet_links_exact_content_across_rooms_and_clears_actions_and_sources() {
    let cards = library();
    let sheet = file::decode(SAMPLE).unwrap();
    let mut sel = Selection::default();
    let key = cards.rows()[0].0;
    sel.targets.insert(5);
    sel.reactions.insert(key, Action::Blink);
    sel.limits.attempts = 7;
    let mut other = CardLibrary::default();
    let mut rows = cards
        .rows()
        .iter()
        .rev()
        .map(|r| r.1.clone())
        .collect::<Vec<_>>();
    rows[0].seconds += 1;
    other.update(&rows);
    assert_eq!(sheet.apply(&other, &mut sel), Err(MISSING));
    assert!(sel.cards.is_empty() && sel.targets.contains(&5) && sel.reactions.contains_key(&key));
    rows[0].seconds -= 1;
    other.update(&rows);
    sheet.apply(&other, &mut sel).unwrap();
    assert!(sel.targets.is_empty() && sel.reactions.is_empty());
    assert_eq!(sel.limits.attempts, 7);
    assert_eq!(sel.cards.len(), 4);
    let resolved = Sheet::from_selection(&sel).resolve(&other, false).unwrap();
    assert_eq!(resolved[0].1.word, "青豆");
    let rule = &resolved[3].1;
    for term in ["  桔子", "小橘", " ORAnGE ", "橘子"] {
        assert!(rule.matches(term));
    }
    for term in ["你好小橘", "大橘子", "小 橘", "Orange!", "Oran\u{200b}ge"] {
        assert!(!rule.matches(term));
    }
    assert_eq!(
        resolved
            .iter()
            .map(|(_, rule)| rule.words().count())
            .sum::<usize>(),
        14
    );
}

#[test]
fn keyword_file_excludes_authority_and_rejects_malformed_or_ambiguous_entries() {
    let cards = library();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("常用.orange-keywords");
    let mut sel = Selection::default();
    file::decode(SAMPLE)
        .unwrap()
        .apply(&cards, &mut sel)
        .unwrap();
    sel.targets.insert(7);
    sel.reactions.insert(cards.rows()[1].0, Action::Greet);
    let sheet = Sheet::from_selection(&sel);
    file::write(&path.with_extension(""), &sheet).unwrap();
    let bytes = fs::read(&path).unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    for field in [
        "target",
        "greet",
        "limits",
        "approval",
        "小红球",
        "session",
        "viewer",
        "ticker",
    ] {
        assert!(!text.contains(field));
    }
    assert!(file::write(&path, &sheet).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(file::read(&path).unwrap().resolve(&cards, false).is_ok());
    assert!(file::write(&dir.path().join("bad.txt"), &sheet).is_err());
    assert!(file::decode(&[32; 16385]).is_err());
    for item in [
        json!({"version":2}),
        json!({"responses":[]}),
        json!({"approved":true}),
    ] {
        let mut raw = serde_json::to_value(&sheet).unwrap();
        raw.as_object_mut()
            .unwrap()
            .extend(item.as_object().unwrap().clone());
        assert!(file::decode(&serde_json::to_vec(&raw).unwrap()).is_err());
    }
    let mut duplicate = file::read(&path).unwrap();
    duplicate.responses[1].card = duplicate.responses[0].card;
    assert!(duplicate.validate().is_err());
    for aliases in [
        vec!["123"],
        vec!["豆豆"],
        vec!["CAT", "cat"],
        vec!["  dog"],
        vec!["a\u{200b}b"],
        vec!["line\nbreak"],
        vec!["a\u{202e}"],
        vec!["abcdefghijklmnopq"],
        vec!["a", "b", "c", "d", "e", "f"],
    ] {
        let mut bad = file::decode(SAMPLE).unwrap();
        bad.responses[0].aliases = aliases.into_iter().map(str::to_string).collect();
        assert!(bad.apply(&cards, &mut sel).is_err());
        assert!(sel.targets.contains(&7));
    }
}

#[test]
fn keyword_local_tryout_uses_the_same_exact_words_without_sources_or_approval() {
    let cards = library();
    let mut sel = Selection::default();
    file::decode(SAMPLE)
        .unwrap()
        .apply(&cards, &mut sel)
        .unwrap();
    for term in [" ORANGE  ", "橘子", "桔子", "小橘"] {
        assert_eq!(lookup(&sel, &cards, term).unwrap().unwrap().word, "橘子");
    }
    assert!(lookup(&sel, &cards, "小橘你好").unwrap().is_none());
    sel.aliases.insert(cards.rows()[1].0, "桔子".into());
    assert!(matches!(lookup(&sel, &cards, "桔子"), Err(CONFLICT)));
    assert!(sel.targets.is_empty() && sel.reactions.is_empty());
}

#[test]
fn keyword_phrase_editor_updates_the_bound_group_from_typed_lines() {
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let cards = library();
    let (key, card) = &cards.rows()[0];
    let mut text = String::new();
    let mut frame = |events| {
        ctx.run(
            egui::RawInput {
                focused: true,
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| editor(ui, key, card, &mut text));
            },
        )
    };
    let hit = |output: egui::FullOutput, prefix: &str| {
        output
            .shapes
            .into_iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = s.shape
                    && t.galley.job.text.starts_with(prefix)
                {
                    return Some(t.visual_bounding_rect().center());
                }
                None
            })
            .expect("phrase editor control")
    };
    for prefix in ["其他触发词", "例如"] {
        frame(vec![]);
        let pos = hit(frame(vec![]), prefix);
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(pos), click(true)]);
        frame(vec![click(false)]);
    }
    frame(vec![egui::Event::Paste("  桔子  \n\n小橘\nOrange".into())]);
    assert_eq!(
        entries(&text).collect::<Vec<_>>(),
        ["桔子", "小橘", "Orange"]
    );
}

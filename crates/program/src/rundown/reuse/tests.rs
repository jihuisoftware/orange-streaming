use super::*;
use crate::{gesture::Action, rundown::Kind};

fn frozen() -> Script {
    let mark = Mark {
        at_ms: 150,
        action: Action::Greet,
    };
    Script {
        opening: "Welcome".into(),
        opening_gestures: vec![mark],
        items: ["A", "B", "C"]
            .map(|name| Segment {
                title: name.into(),
                text: format!("Talk about {name}"),
                kind: Kind::Product,
                gestures: vec![mark],
            })
            .to_vec(),
    }
}

#[test]
fn programme_versions_preserve_the_destination_and_frozen_order() {
    let old = frozen();
    let mut draft = Rundown {
        review_answers: true,
        show_captions: true,
        looping: true,
        insert_wait_secs: 17,
        ..Default::default()
    };
    draft.items.push(Segment {
        title: "Draft".into(),
        text: String::new(),
        kind: Kind::Closing,
        gestures: vec![],
    });
    let mut line = String::from("Local");
    let prior = Script::capture(&line, &draft);
    let mut pick = old.select_all();
    pick.checked[1] = false;
    pick.append = true;
    let append = old.prepare(&prior, &pick).unwrap();
    assert_eq!(
        append.items,
        [
            prior.items[0].clone(),
            old.items[0].clone(),
            old.items[2].clone()
        ]
    );
    append.install(&mut line, &mut draft);
    assert!(draft.review_answers && draft.show_captions && draft.looping);
    assert_eq!(draft.insert_wait_secs, 17);
    assert_eq!(line, "Welcome");
    assert_eq!(draft.opening_gestures, old.opening_gestures);
    pick.append = false;
    pick.opening = false;
    let replace = old.prepare(&prior, &pick).unwrap();
    assert_eq!(replace.opening, "Local");
    assert!(replace.opening_gestures.is_empty());
    assert_eq!(replace.items, [old.items[0].clone(), old.items[2].clone()]);
    assert_eq!(old, frozen());
}

#[test]
fn programme_versions_opening_alone_keeps_the_list() {
    let old = frozen();
    let mut prior = old.clone();
    prior.opening = "New opening".into();
    prior.items.reverse();
    let mut pick = old.select_all();
    pick.checked.fill(false);
    let next = old.prepare(&prior, &pick).unwrap();
    assert_eq!(next.items, prior.items);
    assert_eq!(next.opening, old.opening);
    assert!(old.prepare(&next, &pick).is_err());
    pick.opening = false;
    assert!(old.prepare(&prior, &pick).is_err());
    pick.checked.push(true);
    assert!(old.prepare(&prior, &pick).is_err());
}

#[test]
fn programme_versions_reject_bad_marks_and_overflow_before_mutating() {
    let mut old = frozen();
    let mut pick = old.select_all();
    pick.append = true;
    let mut draft = old.clone();
    draft.items.resize(Rundown::MAX, old.items[0].clone());
    assert!(old.prepare(&draft, &pick).is_err());
    draft.items.truncate(24);
    for item in &mut draft.items {
        item.text = "a".repeat(2000);
    }
    old.items[2].text = "b".repeat(2000);
    assert!(old.prepare(&draft, &pick).is_err());
    assert_eq!(draft.items.len(), 24);
    pick.append = false;
    assert!(old.prepare(&draft, &pick).is_ok());
    old.items[0].gestures.push(old.opening_gestures[0]);
    assert!(old.prepare(&draft, &pick).is_err());
    let mut json = serde_json::to_value(frozen()).unwrap();
    json["review_answers"] = false.into();
    assert!(serde_json::from_value::<Script>(json).is_err());
}

#[test]
fn programme_versions_are_read_only_operator_requests() {
    use crate::team::{Action, Role};
    for request in [
        Action::ProgrammeVersions {
            room: 2,
            before: Some(99),
        },
        Action::ProgrammeVersion { room: 2, show: 1 },
    ] {
        assert_eq!(request.permission(), Role::Operator);
        assert!(!request.changes_data());
    }
}

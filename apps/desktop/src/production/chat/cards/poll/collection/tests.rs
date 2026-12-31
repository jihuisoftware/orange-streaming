use super::*;
use orange_program::scene::{
    Deck, Input,
    capture::{Kind, Target},
};
use std::fs;

fn camera(group: &str) -> Scene {
    let mut scene = Scene::new(9, "private-title".into());
    scene
        .add(Input::Capture {
            source: Kind::Camera,
            target: Some(Target::Camera {
                group: group.into(),
                stream: "private-stream".into(),
                max_width: 1280,
                fps: 25,
            }),
            stretch: false,
            standby_on_loss: true,
        })
        .unwrap();
    scene
}

#[test]
fn poll_book_restores_only_matching_local_previews_and_keeps_chat_selection() {
    let original = camera("source-private");
    let mut form = Form::example();
    form.excluded.insert(13);
    form.routes.slots[1] = Some(original.clone());
    let mut library = Library::default();
    library.append(&form, &[original]).unwrap();
    let question = &library.book.questions[0];
    let old_label = question.question.clone();
    let bytes = serde_json::to_string(&library.book).unwrap();
    for forbidden in [
        "private",
        "excluded",
        "counts",
        "sources",
        "connection",
        "stream",
        "target",
        "continuation",
    ] {
        assert!(!bytes.contains(forbidden));
    }
    let restored = file::decode(bytes.as_bytes()).unwrap();
    let here = camera("receiver-private");
    let mut dest = Form::default();
    dest.excluded.insert(4);
    restored.questions[0]
        .fill(&mut dest, std::slice::from_ref(&here), false)
        .unwrap();
    assert_eq!(dest.excluded.iter().copied().collect::<Vec<_>>(), [4]);
    assert_eq!(dest.routes.slots[1].as_ref(), Some(&here));
    assert_eq!(dest.question, old_label);
    // Changing a non-device field invalidates the fingerprint. No partial
    // replacement, even if the previous draft has another valid binding.
    let mut moved = here.clone();
    moved.background = [5, 97, 31];
    dest.question = "keep this".into();
    assert!(
        question
            .fill(&mut dest, std::slice::from_ref(&moved), false)
            .is_err()
    );
    assert_eq!(dest.question, "keep this");
    assert_eq!(dest.routes.slots[1].as_ref(), Some(&here));
    assert!(library.append(&dest, &[moved]).is_err());
    assert_eq!(library.book.questions.len(), 1);
    restored.questions[0].fill(&mut dest, &[], true).unwrap();
    assert_eq!(dest.question, old_label);
    assert!(dest.excluded.contains(&4) && dest.routes.slots.iter().all(Option::is_none));
}

#[test]
fn poll_book_rejects_unknown_state_bad_questions_and_oversized_or_invalid_files() {
    let valid = serde_json::to_value(file::decode(EXAMPLE).unwrap()).unwrap();
    for (at, value) in [
        ("/version", serde_json::json!(2)),
        ("/questions/0/seconds", serde_json::json!(121)),
        (
            "/questions/0/question",
            serde_json::json!("hidden\u{202e}rtl"),
        ),
        (
            "/questions/1/choices",
            serde_json::json!([{"label":"A"},{"label":"a"}]),
        ),
        (
            "/questions/0/choices/0/scene/scene_sha256",
            serde_json::json!("abc"),
        ),
        (
            "/questions/0/choices/0/scene/scene_id",
            serde_json::json!(0),
        ),
    ] {
        let mut bad = valid.clone();
        *bad.pointer_mut(at).unwrap() = value;
        assert!(
            file::decode(&serde_json::to_vec(&bad).unwrap()).is_err(),
            "{at}"
        );
    }
    for at in [
        "",
        "/questions/0",
        "/questions/0/choices/0",
        "/questions/0/choices/0/scene",
    ] {
        let mut bad = valid.clone();
        bad.pointer_mut(at).unwrap()["counts"] = serde_json::json!([1, 2]);
        assert!(file::decode(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("街角.orange-polls");
    let book = file::decode(EXAMPLE).unwrap();
    file::write(&path.with_extension(""), &book).unwrap();
    assert_eq!(file::read(&path).unwrap(), book);
    let mut changed = book.clone();
    changed.questions.reverse();
    assert!(file::write(&path, &changed).is_err());
    assert_eq!(file::read(&path).unwrap(), book);
    assert!(file::write(&path.with_extension("txt"), &book).is_err());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    fs::write(&path, vec![b' '; 65537]).unwrap();
    assert!(file::read(&path).is_err());
    assert!(file::decode(b"{}").is_err());
    assert!(file::decode(b"").is_err());
}

#[test]
fn poll_book_import_and_reordering_are_atomic_and_do_not_select_a_scene() {
    let mut library = Library::default();
    let old = Form::example();
    library.append(&old, &[]).unwrap();
    let book = file::decode(EXAMPLE).unwrap();
    let deck = Deck::default();
    assert_eq!(book.links(&[]), (7, 7));
    let initial = library.book.clone();
    assert!(library.install(book.clone(), &deck.scenes, false).is_err());
    assert_eq!(library.book, initial);
    library.install(book.clone(), &deck.scenes, true).unwrap();
    assert_eq!(library.selected, 1);
    assert_eq!(library.book.links(&[]), (0, 0));
    library.move_to(2);
    assert_eq!(library.selected, 2);
    assert_eq!(library.book.questions[1].seconds, 20);
    assert_eq!(library.book.questions[2].seconds, 30);
    for _ in 4..LIMIT - 1 {
        library.append(&old, &[]).unwrap();
    }
    let before = library.book.clone();
    assert!(library.install(book, &[], true).is_err());
    assert_eq!(library.book, before);
    library.append(&old, &[]).unwrap();
    assert!(library.append(&old, &[]).is_err());
    assert_eq!(library.book.questions.len(), LIMIT);
}

impl Library {
    pub(crate) fn fixture_export(&self, path: &std::path::Path) {
        assert_eq!(self.book.questions.len(), 3);
        file::write(path, &self.book).unwrap();
    }
    pub(crate) fn fixture_read(&mut self, path: &std::path::Path) {
        assert!(self.book.questions.is_empty());
        self.pending = Some(file::read(path).unwrap());
    }
}

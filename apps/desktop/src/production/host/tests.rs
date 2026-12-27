use super::*;
#[cfg(any(windows, target_os = "macos"))]
mod captions;
mod catalogue;
mod gestures;
#[cfg(any(windows, target_os = "macos"))]
mod reuse;
use orange_avatar::Asset;
use orange_program::{
    materials::Card,
    presenter::Presenter,
    scene::{Deck, ImageStore},
};

fn fixture(dir: &Path) -> (Editor, Asset) {
    let mut e = Editor::with_assets(Deck::default(), Ok(ImageStore::new(dir))).independent();
    let a = Asset::Builtin {
        id: "orange-duck".into(),
    };
    e.select_actor(&a, "小橘");
    (e, a)
}

#[test]
fn script_is_explicit_and_freezes_only_approved_materials_and_the_chosen_voice() {
    let dir = tempfile::tempdir().unwrap();
    let (editor, a) = fixture(dir.path());
    let digest = a.content_digest().unwrap();
    let mut d = Draft::open(dir.path());
    d.plan.opening = "本地开场内容".into();
    let mut p = Presenter {
        persona: "讲解员".into(),
        ..Default::default()
    };
    p.voice.rate_percent = 125;
    d.plan.sheet.presenters.insert(digest.into(), p);
    d.plan.sheet.presenters.insert(
        "a".repeat(64),
        Presenter {
            persona: "other-presenter".into(),
            ..Default::default()
        },
    );
    for (code, approved) in [("public", true), ("unpublished", false)] {
        d.plan.sheet.materials.cards.push(Card {
            code: code.into(),
            title: "春茶".into(),
            facts: code.into(),
            approved,
            ..Default::default()
        });
    }
    d.save();
    assert!(!d.dirty());
    let mut d = Draft::open(dir.path());
    assert!(!d.enabled && d.review_required());
    assert!(d.freeze(&editor, None).unwrap().is_none());
    let idle = d.freeze(&editor, Some(digest)).unwrap().unwrap();
    assert!(idle.get("opening").is_none() && idle.get("rundown").is_none());
    d.enabled = true;
    assert!(d.freeze(&editor, Some("different")).is_err());
    let h = d.freeze(&editor, None).unwrap().unwrap();
    assert_eq!(
        h["rundown"]["presenters"][digest]["voice"]["rate_percent"],
        125
    );
    assert_eq!(h["opening"], "本地开场内容");
    assert_eq!(
        h["rundown"]["materials"]["cards"].as_array().unwrap().len(),
        1
    );
    assert!(!h.to_string().contains("unpublished") && !h.to_string().contains("other-presenter"));
    assert_eq!(d.plan.sheet.materials.cards.len(), 2);
    assert_eq!(d.plan.sheet.presenters.len(), 2);
}

#[test]
fn damaged_notebook_never_changes_a_plain_broadcast_or_overwrites_user_content() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("presenter.json");
    fs::write(&path, b"corrupt").unwrap();
    let (editor, _) = fixture(dir.path());
    let mut d = Draft::open(dir.path());
    assert!(d.damaged);
    assert!(d.freeze(&editor, None).unwrap().is_none());
    d.enabled = true;
    d.save();
    assert!(d.freeze(&editor, None).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"corrupt");
}

use super::*;
use crate::relay::scenes::PlacementDesk;
use orange_program::scene::slideshow::{Show, Slide};
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn image(root: &Path, name: &str, color: [u8; 4]) -> std::path::PathBuf {
    let path = root.join(name);
    image::RgbaImage::from_pixel(96, 54, image::Rgba(color))
        .save(&path)
        .unwrap();
    path
}

fn fixture(dir: &Path) -> (Deck, String, String) {
    let store = ImageStore::new(dir);
    let old = store
        .import_file(&image(dir, "old.png", [212, 18, 16, 255]))
        .unwrap();
    let new = store
        .import_file(&image(dir, "new.png", [12, 205, 71, 255]))
        .unwrap();
    let mut a = Scene::new(1, "Main".into());
    a.add(Input::Image {
        digest: old.clone(),
        stretch: true,
    })
    .unwrap();
    a.layers[0].overlay = true;
    a.layers[0].portrait.effects.mirror = true;
    let mut b = Scene::new(2, "Donor".into());
    b.add(Input::Image {
        digest: new.clone(),
        stretch: false,
    })
    .unwrap();
    b.add(Input::Image {
        digest: old.clone(),
        stretch: true,
    })
    .unwrap();
    b.layers[1].locked = true;
    b.add(Input::Slideshow {
        show: Show {
            slides: [500, 750]
                .map(|duration_ms| Slide {
                    duration_ms,
                    digest: old.clone(),
                })
                .into(),
            ..Default::default()
        },
    })
    .unwrap();
    b.layers[2].landscape.visible = false;
    b.layers[2].portrait.visible = false;
    let mut deck = Deck::default();
    deck.scenes[0] = a;
    deck.scenes[1] = b;
    (deck, old, new)
}

impl PlacementDesk {
    pub(crate) fn wait_image_job(&mut self) {
        settle(self)
    }
    pub(crate) fn replacement_checked(&self) -> bool {
        self.editor
            .replacement
            .as_ref()
            .is_some_and(|p| p.preview.is_some())
    }
}

fn settle(desk: &mut PlacementDesk) {
    // Applying a proposal schedules the new preview for the following frame.
    let mut idle = false;
    let until = Instant::now() + Duration::from_secs(12);
    loop {
        desk.draw(vec![]);
        if !desk.editor.media.busy()
            && desk
                .editor
                .replacement
                .as_ref()
                .is_none_or(|p| p.job.is_none())
        {
            if idle {
                break;
            }
            idle = true;
        } else {
            idle = false;
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn selecting_occurrences_saves_once_and_undo_restores_both_scenes() {
    let tmp = tempfile::tempdir().unwrap();
    let (deck, old, new) = fixture(tmp.path());
    let mut desk = PlacementDesk::with_deck(tmp.path(), deck.clone());
    settle(&mut desk);
    desk.click("批量换图…");
    assert!(desk.editor.pending() && desk.editor.ready().is_none());
    desk.click("选中全部未锁定引用");
    let panel = desk.editor.replacement.as_ref().unwrap();
    assert_eq!(panel.chosen.len(), 3);
    assert_eq!(panel.source, old);
    desk.click("使用房间图片");
    desk.click("Donor #2 · 图层 1");
    settle(&mut desk);
    desk.click("检查并预览换图");
    settle(&mut desk);
    let panel = desk.editor.replacement.as_ref().unwrap();
    assert!(panel.preview.is_some(), "{}", panel.error);
    assert!(desk.saves.is_empty() && desk.editor.ready().is_none());
    desk.click("Donor #2 · 图层 3 · 第 2 张");
    assert!(desk.editor.replacement.as_ref().unwrap().preview.is_none());
    desk.click("检查并预览换图");
    settle(&mut desk);
    desk.click("确认应用换图");
    settle(&mut desk);
    assert_eq!(desk.saves.len(), 1);
    let changed = desk.saves[0].clone();
    let keys = replace::references(&changed)
        .map(|(_, _, k)| k)
        .collect::<Vec<_>>();
    assert_eq!(
        keys,
        [
            new.as_str(),
            new.as_str(),
            old.as_str(),
            new.as_str(),
            old.as_str()
        ]
    );
    assert_eq!(changed.scenes[1].layers[1], deck.scenes[1].layers[1]);
    assert_eq!(
        changed.scenes[0].layers[0].portrait,
        deck.scenes[0].layers[0].portrait
    );
    assert!(changed.scenes[0].layers[0].overlay);
    desk.click("撤销");
    settle(&mut desk);
    assert_eq!(desk.saves.last(), Some(&deck));
    desk.click("重做");
    settle(&mut desk);
    assert_eq!(desk.saves.last(), Some(&changed));
}

#[test]
fn staged_file_can_repair_a_missing_original_and_cancel_leaves_no_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let store = ImageStore::new(tmp.path());
    let (mut deck, _, _) = fixture(tmp.path());
    let Input::Image { digest, .. } = &mut deck.scenes[0].layers[0].input else {
        panic!()
    };
    *digest = "f".repeat(64);
    let path = image(tmp.path(), "unpublished.png", [25, 40, 221, 255]);
    let image = StagedImage::read(&path).unwrap();
    let mut desk = PlacementDesk::with_deck(tmp.path(), deck.clone());
    settle(&mut desk);
    assert!(desk.editor.ready().is_none());
    desk.click("批量换图…");
    desk.editor.replacement.as_mut().unwrap().candidate = Some(image.clone());
    desk.click("检查并预览换图");
    settle(&mut desk);
    let panel = desk.editor.replacement.as_ref().unwrap();
    assert!(panel.preview.as_ref().unwrap().before.is_none());
    desk.draw(vec![egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }]);
    assert!(desk.editor.replacement.is_none() && desk.saves.is_empty());
    assert!(store.stage_existing(image.digest()).is_err());
    assert!(store.stage_existing("../old.png").is_err());
    desk.click("批量换图…");
    desk.editor.replacement.as_mut().unwrap().candidate = Some(image.clone());
    desk.click("检查并预览换图");
    settle(&mut desk);
    std::fs::write(&path, b"file changed after inspection").unwrap();
    desk.click("确认应用换图");
    settle(&mut desk);
    let saved = store.stage_existing(image.digest()).unwrap();
    assert_eq!(saved.size(), (96, 54));
    assert!(desk.editor.ready().is_some());
    assert_eq!(desk.saves.len(), 1);
}

#[test]
fn preview_of_a_repeated_slide_cannot_shift_unrelated_shows_or_the_saved_order() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut deck, old, new) = fixture(tmp.path());
    let key = Reference {
        scene: 2,
        layer: 3,
        page: 2,
    };
    let Input::Slideshow { show } = &mut deck.scenes[1].layers[2].input else {
        panic!()
    };
    show.slides[1].digest = new.clone();
    let before = deck.clone();
    let viewed = layout(&deck.scenes[1], key);
    assert_eq!(
        viewed.layers[2].image_digests().collect::<Vec<_>>(),
        [new.as_str(), old.as_str()]
    );
    assert_eq!(deck, before);
    let mut different = deck.scenes[1].clone();
    different.id = 1;
    assert_eq!(layout(&different, key), different);
}

use super::*;

#[test]
fn crop_selection_clips_and_reverses_within_the_visible_bitmap() {
    let area = egui::Rect::from_min_size(egui::pos2(20., 40.), egui::vec2(500., 200.));
    assert_eq!(
        window(area, egui::pos2(420., 160.), egui::pos2(120., 60.)),
        Some(Rect {
            x: 200,
            y: 100,
            w: 600,
            h: 500
        })
    );
    assert_eq!(
        window(area, egui::pos2(100., 80.), egui::pos2(900., 390.)),
        Some(Rect {
            x: 160,
            y: 200,
            w: 840,
            h: 800
        })
    );
    assert!(window(area, area.min, area.min + egui::vec2(1., 1.)).is_none());
    assert!(window(area, egui::pos2(0., 0.), egui::pos2(10., 20.)).is_none());
}

use crate::relay::scenes::PlacementDesk as Desk;
use orange_program::scene::{Deck, ImageStore, Input, effects::Rotation};

impl Desk {
    pub(crate) fn await_crop_source(&mut self) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(12);
        loop {
            self.draw(vec![]);
            if self
                .editor
                .preview
                .as_ref()
                .is_some_and(|p| p.mixer.mask_view(1).is_some())
            {
                break;
            }
            assert!(
                std::time::Instant::now() < until,
                "source missing in preview"
            );
            std::thread::sleep(std::time::Duration::from_millis(18));
        }
    }
    pub(crate) fn crop_drag(&mut self, from: [f32; 2], to: [f32; 2]) {
        let before = self.editor.deck.clone();
        let area = self.area();
        let p = self.editor.preview.as_ref().unwrap();
        let v = p.mixer.mask_view(1).unwrap();
        let [w, h] = p.mixer.size();
        let point = |xy: [f32; 2]| {
            area.min
                + area.size()
                    * egui::vec2(
                        (v.left as f32 + v.width as f32 * xy[0]) / w as f32,
                        (v.top as f32 + v.height as f32 * xy[1]) / h as f32,
                    )
        };
        let a = point(from);
        let b = point(to);
        self.button(a, true);
        self.draw(vec![egui::Event::PointerMoved(a.lerp(b, 0.5))]);
        self.draw(vec![egui::Event::PointerMoved(b)]);
        self.button(b, false);
        self.draw(vec![]);
        assert!(
            self.editor.crop.active() && self.editor.pending() && self.editor.ready().is_none()
        );
        assert_eq!(self.editor.deck, before);
    }
    pub(crate) fn proposed_crop(&self) -> Option<Rect> {
        self.editor.crop.edit.as_ref().and_then(Edit::result)
    }
}

fn picture(dir: &std::path::Path) -> Deck {
    let path = dir.join("test.png");
    let image = image::RgbaImage::from_fn(800, 400, |x, y| {
        if (365..435).contains(&x) && (175..225).contains(&y) {
            image::Rgba([244, 34, 23, 255])
        } else if x < 400 {
            image::Rgba([10, 185, 30, 255])
        } else {
            image::Rgba([20, 32, 196, 255])
        }
    });
    image.save(&path).unwrap();
    let digest = ImageStore::new(dir).import_file(&path).unwrap();
    let mut scene = Scene::new(1, "Source".into());
    scene
        .add(Input::Image {
            digest,
            stretch: false,
        })
        .unwrap();
    let l = &mut scene.layers[0];
    l.masks.push(Rect {
        x: 420,
        y: 410,
        w: 160,
        h: 180,
    });
    l.portrait.effects.rotation = Rotation::Right;
    l.portrait.effects.mirror = true;
    let mut deck = Deck::default();
    deck.scenes[0] = scene;
    deck
}

#[test]
fn crop_preview_pan_resize_confirm_and_reopen_keep_existing_masks() {
    let temp = tempfile::tempdir().unwrap();
    let original = picture(temp.path());
    let mut ui = Desk::with_deck(temp.path(), original.clone());
    ui.await_crop_source();
    ui.click("画布裁剪");
    ui.crop_drag([0.75, 0.85], [0.25, 0.15]);
    let proposal = ui.proposed_crop().unwrap();
    assert!(
        proposal.x.abs_diff(250) <= 3
            && proposal.y.abs_diff(150) <= 4
            && proposal.w.abs_diff(500) <= 5
            && proposal.h.abs_diff(700) <= 7,
        "{proposal:?}"
    );
    ui.crop_drag([0.5, 0.5], [0.55, 0.55]);
    let moved = ui.proposed_crop().unwrap();
    assert!(moved.x.abs_diff(300) <= 5 && moved.y.abs_diff(200) <= 6);
    assert_eq!((moved.w, moved.h), (proposal.w, proposal.h));
    ui.crop_drag([0.8, 0.9], [0.91, 0.81]);
    let resized = ui.proposed_crop().unwrap();
    assert_eq!((resized.x, resized.y), (moved.x, moved.y));
    assert!(resized.w > moved.w && resized.h < moved.h);
    ui.click("预览裁剪");
    assert_eq!(ui.editor.deck, original);
    let p = ui.editor.preview.as_ref().unwrap();
    assert_eq!(
        p.mixer.mask_view(1).unwrap().source_crop(Rect::FULL),
        Some(resized)
    );
    assert!(p.pixels.as_chunks::<4>().0.iter().all(|px| px[0] < 150));
    assert!(ui.editor.ready().is_none() && ui.saves.is_empty());
    ui.click("返回框选");
    assert_eq!(ui.proposed_crop(), Some(resized));
    ui.click("1:1");
    let square = Rect {
        x: 250,
        y: 0,
        w: 500,
        h: 1000,
    };
    assert_eq!(ui.proposed_crop(), Some(square));
    ui.click("预览裁剪");
    ui.click("应用裁剪");
    ui.await_crop_source();
    let mut expected = original.clone();
    expected.scenes[0].layers[0].landscape.crop = square;
    assert_eq!(ui.saves, [expected.clone()]);
    assert_eq!(ui.editor.ready(), Some(expected.current()));
    ui.click("撤销");
    ui.await_crop_source();
    assert_eq!(ui.editor.ready(), Some(original.current()));
    ui.click("重做");
    ui.await_crop_source();
    let path = temp.path().join("cropped.orange-scene");
    ImageStore::new(temp.path())
        .export_scene(ui.editor.ready().unwrap(), &path)
        .unwrap();
    let copy = ImageStore::new(&temp.path().join("other"))
        .import_scene(&path)
        .unwrap();
    assert_eq!(copy, *expected.current());
}

#[test]
fn crop_rotated_portrait_is_isolated_and_cancel_discards_review() {
    let temp = tempfile::tempdir().unwrap();
    let mut deck = picture(temp.path());
    deck.scenes[0].layers[0].portrait.crop = Rect {
        x: 100,
        y: 0,
        w: 800,
        h: 1000,
    };
    let mut ui = Desk::with_deck(temp.path(), deck.clone());
    ui.await_crop_source();
    ui.click(Canvas::Portrait.label());
    ui.await_crop_source();
    ui.click("画布裁剪");
    ui.crop_drag([0.2, 0.25], [0.6, 0.75]);
    let result = ui.proposed_crop().unwrap();
    assert!(
        result.x.abs_diff(300) <= 4
            && result.y.abs_diff(200) <= 5
            && result.w.abs_diff(400) <= 5
            && result.h.abs_diff(400) <= 8,
        "{result:?}"
    );
    ui.click("预览裁剪");
    ui.draw(vec![egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    ui.await_crop_source();
    assert_eq!(ui.editor.ready(), Some(deck.current()));
    assert!(ui.saves.is_empty());
    ui.click("画布裁剪");
    ui.click("匹配图层");
    let crop = ui.proposed_crop().unwrap();
    assert_eq!(
        crop,
        Rect {
            x: 100,
            y: 50,
            w: 800,
            h: 900
        }
    );
    ui.click("预览裁剪");
    ui.click("取消裁剪");
    ui.await_crop_source();
    assert_eq!(ui.editor.ready(), Some(deck.current()));
    ui.click("画布裁剪");
    ui.click("匹配图层");
    ui.click("预览裁剪");
    ui.click("应用裁剪");
    ui.await_crop_source();
    deck.scenes[0].layers[0].portrait.crop = crop;
    assert_eq!(ui.saves, [deck]);
}

#[test]
fn crop_cannot_commit_after_source_resolution_or_layer_changes() {
    let temp = tempfile::tempdir().unwrap();
    let deck = picture(temp.path());
    let mut ui = Desk::with_deck(temp.path(), deck.clone());
    ui.await_crop_source();
    ui.click("画布裁剪");
    ui.click("1:1");
    ui.click("预览裁剪");
    ui.editor
        .crop
        .edit
        .as_mut()
        .unwrap()
        .original
        .as_mut()
        .unwrap()
        .source = [801, 400];
    ui.draw(vec![]);
    assert!(!ui.editor.crop.active() && ui.saves.is_empty());
    ui.await_crop_source();
    assert_eq!(ui.editor.ready(), Some(deck.current()));
    ui.click("画布裁剪");
    ui.click("16:9");
    ui.click("预览裁剪");
    ui.click(Canvas::Portrait.label());
    ui.await_crop_source();
    assert!(!ui.editor.crop.active());
    assert_eq!(ui.editor.ready(), Some(deck.current()));
    assert!(ui.saves.is_empty());
}

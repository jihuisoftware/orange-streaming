use super::super::Editor;
use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2};
use geometry::{Edge::*, HANDLES, solve};
use orange_program::scene::{Deck, ImageStore, Input};
use std::path::Path;

const BASE: Rect = Rect {
    x: 200,
    y: 200,
    w: 400,
    h: 400,
};
fn solid_deck() -> Deck {
    let mut deck = Deck::default();
    let mut s = Scene::new(2, "Layout".into());
    s.background = [18, 21, 28];
    s.add(Input::Solid { rgb: [24, 211, 68] }).unwrap();
    let layer = &mut s.layers[0];
    layer.landscape.bounds = BASE;
    layer.portrait.bounds = BASE;
    deck.scenes[1] = s;
    deck.selected = 2;
    deck
}

/// Exercise pointer input on the real draft texture at the size assigned
/// by the editor. Counting the saves also checks the undo boundary.
pub(crate) struct Desk {
    pub editor: Editor,
    ctx: egui::Context,
    pub saves: Vec<Deck>,
    modifiers: Modifiers,
}

impl Desk {
    pub fn new(dir: &Path) -> Self {
        Self::with_deck(dir, solid_deck())
    }
    pub fn with_deck(dir: &Path, deck: Deck) -> Self {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        Self {
            editor: Editor::with_assets(deck, Ok(ImageStore::new(dir))).independent(),
            ctx,
            saves: vec![],
            modifiers: Modifiers::NONE,
        }
    }
    pub(crate) fn draw(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.ctx.run(
            egui::RawInput {
                focused: true,
                events,
                modifiers: self.modifiers,
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(1320., 1540.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    self.editor.edit(ui, |deck| {
                        deck.validate().unwrap();
                        self.saves.push(deck.clone());
                        Ok(())
                    });
                });
            },
        )
    }

    pub fn click(&mut self, text: &str) {
        self.draw(vec![]);
        let pos = self
            .draw(vec![])
            .shapes
            .into_iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = s.shape
                    && t.galley.job.text == text
                {
                    let r = t.visual_bounding_rect().intersect(s.clip_rect);
                    return r.is_positive().then_some(r.center());
                }
                None
            })
            .unwrap_or_else(|| panic!("missing {text}"));
        self.button(pos, true);
        self.button(pos, false);
    }

    pub(crate) fn button(&mut self, pos: Pos2, pressed: bool) {
        self.draw(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: self.modifiers,
            },
        ]);
    }

    pub(crate) fn area(&mut self) -> egui::Rect {
        self.draw(vec![]);
        let out = self.draw(vec![]);
        let id = self.editor.preview.as_ref().unwrap().texture.id();
        self.ctx
            .tessellate(out.shapes, out.pixels_per_point)
            .into_iter()
            .find_map(|s| {
                if let egui::epaint::Primitive::Mesh(m) = s.primitive
                    && m.texture_id == id
                {
                    return Some(m.calc_bounds());
                }
                None
            })
            .unwrap()
    }

    pub fn drag(&mut self, from: [f32; 2], to: [f32; 2]) -> Pos2 {
        let area = self.area();
        let at = |p: [f32; 2]| area.min + egui::vec2(area.width() * p[0], area.height() * p[1]);
        let (start, end) = (at(from), at(to));
        let original = self.editor.saved.clone();
        let n = self.saves.len();
        self.button(start, true);
        self.draw(vec![Event::PointerMoved(start.lerp(end, 0.45))]);
        self.draw(vec![Event::PointerMoved(end)]);
        self.draw(vec![]);
        assert!(self.editor.placement.active() && self.editor.pending());
        assert!(self.editor.ready().is_none());
        assert_eq!(self.editor.deck, original);
        assert_eq!(self.saves.len(), n);
        end
    }
    pub fn release(&mut self, pos: Pos2) -> Rect {
        self.button(pos, false);
        self.modifiers = Modifiers::NONE;
        self.draw(vec![]);
        assert!(!self.editor.pending());
        self.editor.ready().unwrap().layers[0]
            .layout(self.editor.canvas)
            .bounds
    }
}

#[test]
fn placement_stages_a_resize_and_publishes_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = Desk::new(dir.path());
    ui.click("参考框");
    ui.click("留白 10%");
    assert!(ui.saves.is_empty());
    let end = ui.drag([0.6, 0.6], [0.897, 0.497]);
    let expanded = Rect {
        x: 200,
        y: 200,
        w: 700,
        h: 300,
    };
    let drag = ui.editor.placement.drag.as_ref().unwrap();
    assert_eq!(drag.placement.bounds, expanded);
    assert_eq!(drag.placement.guides, [Some(900), Some(500)]);
    let preview = ui.editor.preview.as_ref().unwrap();
    let [w, h] = preview.mixer.size();
    let index = ((w * 8 / 10) + (h * 4 / 10) * w) * 4;
    assert_eq!(&preview.pixels[index..index + 3], &[24, 211, 68]);
    assert_eq!(ui.release(end), expanded);
    assert_eq!(ui.saves.len(), 1);
    let layer = &ui.saves[0].current().layers[0];
    assert_eq!(layer.portrait.bounds, BASE);
    assert_eq!(layer.landscape.crop, Rect::FULL);
    ui.click("撤销");
    assert_eq!(ui.editor.ready().unwrap().layers[0].landscape.bounds, BASE);
    ui.click("重做");
    assert_eq!(
        ui.editor.ready().unwrap().layers[0].landscape.bounds,
        expanded
    );
    ui.click("对齐图层");
    ui.click("右对齐");
    ui.click("对齐图层");
    ui.click("顶部对齐");
    assert_eq!(ui.editor.ready().unwrap().layers[0].landscape.bounds.y, 100);
    ui.click("对齐图层");
    ui.click("铺满参考框");
    assert_eq!(
        ui.editor.ready().unwrap().layers[0].landscape.bounds,
        geometry::frame(100)
    );
}

#[test]
fn placement_cancel_alt_ratio_and_clean_comparison_are_local() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = Desk::new(dir.path());
    ui.click("对比净版录像");
    let p = ui.drag([0.6, 0.4], [0.8, 0.4]);
    assert_eq!(
        ui.editor.placement.drag.as_ref().unwrap().grip,
        Grip(End, Middle)
    );
    ui.draw(vec![Event::Key {
        key: egui::Key::Escape,
        pressed: true,
        physical_key: None,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert!(!ui.editor.placement.active());
    assert_eq!(ui.release(p), BASE);
    assert!(ui.saves.is_empty());
    ui.modifiers = Modifiers::ALT;
    let p = ui.drag([0.6, 0.4], [0.493, 0.4]);
    let b = ui.release(p);
    assert!((491..=495).contains(&(b.x + b.w)));
    assert_eq!((b.x, b.y, b.h), (200, 200, 400));
    ui.click("撤销");
    ui.modifiers = Modifiers::SHIFT;
    let p = ui.drag([0.6, 0.6], [0.85, 0.63]);
    let b = ui.release(p);
    assert_eq!(b.w, b.h);
    assert!(b.w > 500 && b.w < 650);
    assert!(ui.editor.preview.as_ref().unwrap().clean.is_some());
}

#[test]
fn placement_snaps_only_visible_stationary_peers_and_handles_minimum_sizes() {
    let mut scene = solid_deck().current().clone();
    let mut peer = scene.layers[0].clone();
    peer.id = 2;
    peer.landscape.bounds = Rect {
        x: 771,
        y: 131,
        w: 110,
        h: 200,
    };
    peer.locked = true;
    scene.layers.push(peer);
    let tools = Tools::default();
    let targets = |scene: &Scene| tools.targets(scene, 1, Canvas::Landscape, Clock::Inspect(0));
    let solve_for = |s: &Scene| {
        solve(
            BASE,
            Grip(End, Middle),
            egui::vec2(168., 0.),
            egui::vec2(1000., 500.),
            false,
            &targets(s),
        )
    };
    assert_eq!(solve_for(&scene).guides, [Some(771), None]);
    scene.layers[1].landscape.visible = false;
    assert_eq!(solve_for(&scene).guides, [None, None]);
    scene.layers[1].landscape.visible = true;
    scene.layers[1].landscape.opacity = 0;
    assert_eq!(solve_for(&scene).bounds.w, 568);
    let tiny = Rect {
        x: 989,
        y: 900,
        w: 11,
        h: 10,
    };
    let b = solve(
        tiny,
        Grip(Start, Start),
        egui::vec2(500., 500.),
        egui::vec2(280., 160.),
        false,
        &[Rect::FULL],
    )
    .bounds;
    assert_eq!(
        b,
        Rect {
            x: 990,
            y: 900,
            w: 10,
            h: 10
        }
    );
}

#[test]
fn placement_corners_edges_and_move_always_fit_the_canvas() {
    let b = Rect {
        x: 200,
        y: 140,
        w: 460,
        h: 370,
    };
    for grip in HANDLES.into_iter().chain([MOVE]) {
        for delta in [-2000., -250., 0., 160., 2000.] {
            for ratio in [true, false] {
                let p = solve(
                    b,
                    grip,
                    egui::vec2(delta, -delta),
                    egui::vec2(800., 450.),
                    ratio,
                    &[Rect::FULL],
                );
                let r = p.bounds;
                assert!(r.x + r.w <= SCALE && r.y + r.h <= SCALE && r.w >= 10 && r.h >= 10);
                if grip == MOVE {
                    assert_eq!((r.w, r.h), (b.w, b.h));
                    continue;
                }
                match grip.0 {
                    Start => assert_eq!(r.x + r.w, b.x + b.w),
                    End => assert_eq!(r.x, b.x),
                    Middle => assert_eq!((r.x, r.w), (b.x, b.w)),
                }
                match grip.1 {
                    Start => assert_eq!(r.y + r.h, b.y + b.h),
                    End => assert_eq!(r.y, b.y),
                    Middle => assert_eq!((r.y, r.h), (b.y, b.h)),
                }
                if ratio && grip.0 != Middle && grip.1 != Middle {
                    assert!((r.w as i32 * b.h as i32 - r.h as i32 * b.w as i32).abs() <= 500);
                }
            }
        }
    }
}

#[test]
fn placement_changes_only_the_explicit_key_and_rejects_a_stale_drag() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = Desk::new(dir.path());
    ui.click("图层动效");
    ui.click("添加位置关键帧");
    let initial = ui.editor.saved.clone();
    let end = ui.drag([0.6, 0.4], [0.777, 0.4]);
    ui.release(end);
    let layer = &ui.editor.deck.current().layers[0];
    let key = layer.motion.get(Canvas::Landscape).unwrap().keys[0];
    assert!(key.bounds.w.abs_diff(577) <= 2);
    assert_eq!(layer.landscape.bounds, BASE);
    assert!(layer.motion.get(Canvas::Portrait).is_none());
    ui.click("撤销");
    assert_eq!(ui.editor.deck, initial);
    // Undo reopens animated scenes in playback mode.
    ui.editor.motion.inspect(1000);
    let end = ui.drag([0.6, 0.6], [0.85, 0.74]);
    ui.editor.motion.inspect(0);
    ui.release(end);
    assert_eq!(ui.editor.deck, initial);
    ui.editor.motion.inspect(300);
    let l = &ui.editor.deck.current().layers[0];
    assert!(!editable(l, Canvas::Landscape, &ui.editor.motion));
    assert!(editable(l, Canvas::Portrait, &ui.editor.motion));
    assert_eq!(
        ui.editor.placement.targets(
            ui.editor.deck.current(),
            99,
            Canvas::Landscape,
            Clock::Running(4321)
        ),
        vec![Rect::FULL]
    );
}

#[test]
fn placement_locked_layers_ignore_resize_and_small_boxes_keep_a_move_target() {
    let dir = tempfile::tempdir().unwrap();
    let mut ui = Desk::new(dir.path());
    ui.click("锁定");
    let area = ui.area();
    let from = area.min + area.size() * 0.6;
    let end = area.min + area.size() * 0.85;
    ui.button(from, true);
    ui.draw(vec![Event::PointerMoved(end)]);
    assert!(!ui.editor.placement.active());
    assert_eq!(ui.release(end), BASE);
    assert_eq!(ui.saves.len(), 1);
    let tiny = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(4., 3.));
    assert!(overlay::hit(tiny, tiny.center()).is_none());
    assert_eq!(
        overlay::hit(tiny, tiny.right_bottom()),
        Some(Grip(End, End))
    );
}

#[test]
fn placement_shift_resize_preserves_aspect_when_guides_compete() {
    let b = Rect {
        x: 150,
        y: 150,
        w: 400,
        h: 200,
    };
    let ratio = |delta, targets: &[Rect]| {
        solve(
            b,
            Grip(End, End),
            delta,
            egui::vec2(1000., 500.),
            true,
            targets,
        )
    };
    let a = ratio(egui::vec2(-49., -12.), &[Rect::FULL]);
    assert_eq!(a.guides, [Some(500), None]);
    assert_eq!((a.bounds.w, a.bounds.h), (350, 175));
    let competing = Rect {
        x: 504,
        y: 321,
        w: 30,
        h: 80,
    };
    let a = ratio(egui::vec2(-47., -11.), &[Rect::FULL, competing]);
    assert_eq!((a.bounds.w, a.bounds.h), (354, 177));
    assert_eq!(a.guides, [Some(504), None]);
    let wide = ratio(egui::vec2(999., 999.), &[Rect::FULL]);
    assert_eq!((wide.bounds.w, wide.bounds.h), (850, 425));
}

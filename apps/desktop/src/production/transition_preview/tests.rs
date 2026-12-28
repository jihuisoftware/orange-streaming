use super::super::playlist::preset::Preset;
use super::*;
use orange_program::scene::ImageStore;

#[test]
fn scrubbing_pauses_and_playback_uses_output_frames() {
    let spec = Transition {
        effect: Effect::PushDown,
        duration_ms: 520,
    };
    for (rate, last) in [(Rate::Fps25, 13), (Rate::Fps30, 16)] {
        assert_eq!(Playhead::last(spec, rate), last);
        assert_eq!(Playhead::last(Transition::default(), rate), 1);
        let mut head = Playhead::default();
        let start = Instant::now();
        head.start = Some((start, 2));
        head.advance(start + Duration::from_millis(200), last, rate);
        assert_eq!(head.frame, 2 + u64::from(rate.fps()) / 5);
        head.seek(3);
        head.advance(start + Duration::from_secs(1), last, rate);
        assert_eq!(head.frame, 3);
        head.start = Some((start, 3));
        head.advance(start + Duration::from_secs(1), last, rate);
        assert_eq!(head.frame, last);
        assert!(head.start.is_none());
        head.repeat = true;
        head.start = Some((start, 0));
        head.advance(start + Duration::from_secs(1), last, rate);
        assert_eq!(
            head.frame,
            u64::from(rate.fps()) - last - 1 - u64::from(rate.fps() / 3)
        );
        assert!(head.start.is_some());
    }
}

#[test]
fn rehearsal_changes_only_the_chosen_draft_after_explicit_apply() {
    let temp = tempfile::tempdir().unwrap();
    let deck = Deck::default();
    Preset::fixture(&deck.scenes, &[1, 2, 1], 2)
        .install(temp.path(), &deck.scenes)
        .unwrap();
    let mut list = playlist::Panel::for_room(temp.path());
    let original = list.transitions();
    let editor = Editor::with_assets(deck.clone(), Ok(ImageStore::new(temp.path()))).independent();
    let ctx = egui::Context::default();
    let mut preview = Preview::default();
    let mut manual = transitions::Panel::default();
    preview.open(&deck, manual.selected());
    preview.pick_entry(1, list.transitions(), 1);
    assert_eq!(preview.ids, [Source::Saved(1), Source::Saved(2)]);
    assert_eq!(preview.controls.selected(), original[1].1);
    let spec = Transition {
        effect: Effect::IrisOpen,
        duration_ms: 800,
    };
    preview.controls.set(spec);
    let click = |preview: &mut Preview,
                 list: &mut playlist::Panel,
                 manual: &mut transitions::Panel,
                 label: &str,
                 enabled| {
        let mut draw = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(760., 940.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        preview.contents(ui, &editor, &Profile::default(), manual, list, enabled);
                    });
                },
            )
        };
        let end = Instant::now() + Duration::from_secs(5);
        let point = loop {
            let output = draw(vec![]);
            if let Some(pt) = output.shapes.iter().find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.job.text == label
                {
                    Some(t.visual_bounding_rect().center())
                } else {
                    None
                }
            }) {
                break pt;
            }
            assert!(Instant::now() < end, "missing {label}");
            std::thread::sleep(Duration::from_millis(5));
        };
        let event = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(vec![egui::Event::PointerMoved(point), event(true)]);
        draw(vec![event(false)]);
    };
    click(&mut preview, &mut list, &mut manual, "下一帧", true);
    assert_eq!(preview.playhead.frame, 1);
    click(&mut preview, &mut list, &mut manual, "终点", true);
    assert_eq!(preview.playhead.frame, 20);
    assert_eq!(manual.selected(), Transition::default());
    click(
        &mut preview,
        &mut list,
        &mut manual,
        "应用到轮播第 2 项",
        false,
    );
    assert_eq!(list.transitions(), original);
    click(&mut preview, &mut list, &mut manual, "应用到手动切场", true);
    assert_eq!(manual.selected(), spec);
    assert_eq!(list.transitions(), original);
    click(
        &mut preview,
        &mut list,
        &mut manual,
        "应用到轮播第 2 项",
        true,
    );
    let mut expected = original.clone();
    expected[1].1 = spec;
    assert_eq!(list.transitions(), expected);
    assert!(list.dirty());
    assert!(!list.change_transition(1, &original, Transition::default()));
    assert_eq!(
        playlist::Panel::for_room(temp.path()).transitions(),
        original
    );
    assert_eq!(editor.saved_scenes(), deck.scenes);
    // Palette edits pause at a visible frame without changing the live
    // transition or a saved playlist step until explicitly applied.
    use orange_program::scene::transition::Palette;
    preview.pick_entry(1, list.transitions(), 1);
    preview.controls.set(Transition {
        effect: Effect::SweepLeft(Palette::ORANGE),
        duration_ms: 800,
    });
    click(&mut preview, &mut list, &mut manual, "深海", true);
    let ocean = Palette {
        main: [16, 50, 85],
        accent: [48, 224, 199],
    };
    let mut custom = Transition {
        effect: Effect::SweepLeft(ocean),
        duration_ms: 800,
    };
    assert_eq!(preview.controls.selected(), custom);
    assert_eq!(preview.playhead.frame, 10);
    assert_eq!(manual.selected(), spec);
    assert_eq!(list.transitions(), expected);
    click(&mut preview, &mut list, &mut manual, "下一帧", true);
    click(&mut preview, &mut list, &mut manual, "对调", true);
    custom.effect = Effect::SweepLeft(Palette {
        main: ocean.accent,
        accent: ocean.main,
    });
    assert_eq!(preview.controls.selected(), custom);
    assert_eq!(preview.playhead.frame, 11);
    click(
        &mut preview,
        &mut list,
        &mut manual,
        "应用到轮播第 2 项",
        true,
    );
    expected[1].1 = custom;
    assert_eq!(list.transitions(), expected);
    assert_eq!(manual.selected(), spec);
    click(&mut preview, &mut list, &mut manual, "应用到手动切场", true);
    assert_eq!(manual.selected(), custom);
    preview.close();
    assert!(!preview.open && preview.selection.is_none());
}

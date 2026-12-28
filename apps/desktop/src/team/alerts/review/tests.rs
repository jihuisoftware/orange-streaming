use super::*;

fn fixture() -> NamedTempFile {
    let mut file = NamedTempFile::new().unwrap();
    writeln!(file, "{}", review::HEADER).unwrap();
    for n in 1..=96 {
        let start = 1000 + (n - 1) * 2000;
        writeln!(file, "1,9,17,45,1000,193000,1,2,193000,192000,1,193000,96,{n},{n},1,44,1,delivery,{start},{},recovered,,,1000,,2,3,4,0",start + 1000).unwrap();
    }
    file.flush().unwrap();
    file
}
fn target() -> Target {
    Target {
        team: 9,
        room: 17,
        show: 45,
        focus: Some(32),
    }
}

#[test]
fn review_requires_the_expected_team_room_show_and_incident() {
    let t = target();
    for wrong in [
        Target { team: 8, ..t },
        Target { room: 18, ..t },
        Target { show: 46, ..t },
        Target {
            focus: Some(97),
            ..t
        },
    ] {
        assert!(Snapshot::load(fixture(), wrong).is_err());
    }
}

#[test]
fn timeline_routes_across_pages_and_latest_selects_the_last_record() {
    let mut view = Snapshot::load(fixture(), target()).unwrap();
    assert_eq!((view.page, view.selected), (0, Some(31)));
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let draw = |data: &mut Snapshot, events| {
        ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100., 850.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| review_ui(ui, data).unwrap());
            },
        )
    };
    let click = |data: &mut Snapshot, pos| {
        let event = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(data, vec![egui::Event::PointerMoved(pos), event(true)]);
        draw(data, vec![event(false)]);
    };
    draw(&mut view, vec![]);
    let frame = draw(&mut view, vec![]);
    let dots = frame
        .shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Circle(c) if c.radius == 2.5 => Some(c.center),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(dots.len(), BINS);
    click(&mut view, dots[54]);
    assert_eq!((view.page, view.selected), (2, Some(81)));
    assert_eq!(view.rows[81 % PAGE].id, 82);
    let next = draw(&mut view, vec![]);
    let latest = next
        .shapes
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Text(t) if t.galley.job.text == "最新告警" => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
        .unwrap();
    click(&mut view, latest);
    assert_eq!((view.page, view.selected), (2, Some(95)));
    assert_eq!(view.rows[95 % PAGE].id, 96);
}

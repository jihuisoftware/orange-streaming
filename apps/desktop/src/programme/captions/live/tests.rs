use super::*;
use orange_program::captions::{Layout, Theme};

fn start() -> Status {
    let mut launch = Settings::launch(Layout::default());
    launch.portrait.style.show_title = false;
    Status {
        active: launch,
        original: launch,
        revision: 0,
        sample_48k: None,
        pending: false,
    }
}

fn click(p: &mut Panel, s: Status, id: &str, label: &str) -> Option<Edit> {
    let ctx = egui::Context::default();
    let mut edit = None;
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                events,
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(910., 1200.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(v) = p.show(ui, Some(id), Some(s), true) {
                        edit = Some(v);
                    }
                });
            },
        )
    };
    draw(vec![]);
    let state = draw(vec![]);
    let pos = state
        .shapes
        .iter()
        .find_map(|item| {
            if let egui::Shape::Text(t) = &item.shape
                && t.galley.job.text == label
            {
                return Some(t.visual_bounding_rect().center());
            }
            None
        })
        .unwrap_or_else(|| panic!("missing {label}"));
    let mouse = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    draw(vec![egui::Event::PointerMoved(pos), mouse(true)]);
    draw(vec![mouse(false)]);
    edit
}

#[test]
fn the_desk_stages_both_views_and_restores_only_after_apply() {
    let mut panel = Panel::default();
    let mut state = start();
    for name in [
        "直播字幕",
        "竖屏字幕",
        "大字双行",
        "横屏字幕",
        "显示播报文字",
    ] {
        assert!(click(&mut panel, state, "a", name).is_none());
    }
    let edit = click(&mut panel, state, "a", "应用本场字幕").unwrap();
    assert!(state.allows(edit));
    assert_eq!(edit.settings.portrait.style.theme, Theme::Yellow);
    assert!(!edit.settings.portrait.style.show_title);
    assert!(!edit.settings.landscape.speech && edit.settings.portrait.speech);
    state.revision = 1;
    state.pending = true;
    assert!(click(&mut panel, state, "a", "应用本场字幕").is_none());
    state.pending = false;
    state.active = edit.settings;
    state.sample_48k = Some(1920);
    assert!(click(&mut panel, state, "a", "恢复开播排版").is_none());
    let revert = click(&mut panel, state, "a", "应用本场字幕").unwrap();
    assert_eq!(revert.settings, state.original);
    assert_eq!(revert.expected, 1);
}

#[test]
fn a_new_session_or_a_competing_revision_drops_uncommitted_changes() {
    let mut p = Panel::default();
    let mut state = start();
    click(&mut p, state, "a", "直播字幕");
    click(&mut p, state, "a", "隐藏两屏字幕和标题");
    assert_ne!(p.draft.as_ref().unwrap().settings, state.active);
    state.revision = 1;
    state.sample_48k = Some(3840);
    state.active.portrait.speech = false;
    assert!(click(&mut p, state, "a", "应用本场字幕").is_none());
    assert_eq!(p.draft.as_ref().unwrap().settings, state.active);
    click(&mut p, state, "a", "隐藏两屏字幕和标题");
    click(&mut p, start(), "b", "直播字幕");
    assert_eq!(p.draft.as_ref().unwrap().settings, start().original);
    assert!(click(&mut p, start(), "b", "应用本场字幕").is_none());
}

use super::*;
mod hold;
mod regions;
use egui::{Context, Event, Pos2};
use serde_json::json;

struct Desk {
    ctx: Context,
    panel: Panel,
    session: String,
    state: Value,
    gate: Option<u64>,
}
impl Desk {
    fn new() -> Self {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        Self {
            ctx,
            panel: Panel::default(),
            session: "one".into(),
            gate: Some(3),
            state: json!({"version":2,"pending":false,"capture_cover":Status::default()}),
        }
    }
    fn frame(&mut self, events: Vec<Event>) -> (Vec<(String, Pos2)>, Option<Edit>) {
        let mut command = None;
        let out = self.ctx.run(
            egui::RawInput {
                events,
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(600., 800.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(edit) =
                        self.panel
                            .show(ui, Some(&self.session), &self.state, self.gate, true, None)
                    {
                        command = Some(edit);
                    }
                });
            },
        );
        let buttons = out
            .shapes
            .into_iter()
            .filter_map(|s| {
                if let egui::Shape::Text(t) = s.shape {
                    Some((t.galley.job.text.clone(), t.visual_bounding_rect().center()))
                } else {
                    None
                }
            })
            .collect();
        (buttons, command)
    }
    fn press(&mut self, name: &str) -> Option<Edit> {
        self.frame(vec![]);
        let pos = self
            .frame(vec![])
            .0
            .into_iter()
            .find(|t| t.0 == name)
            .unwrap_or_else(|| panic!("missing {name}"))
            .1;
        let click = |pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        self.frame(click(true));
        self.frame(click(false)).1
    }
}
#[test]
fn curtain_buttons_require_a_fresh_explicit_release_after_reattachment() {
    let mut d = Desk::new();
    assert_eq!(d.press("采集画面遮挡"), None);
    assert_eq!(
        d.press("遮挡窗口和显示器"),
        Some(Edit::Block {
            group: Group::Screens
        })
    );
    assert_eq!(
        d.press("遮挡摄像头"),
        Some(Edit::Block {
            group: Group::Cameras
        })
    );
    d.state["capture_cover"]["mask"]["screens"] = true.into();
    d.state["capture_cover"]["revision"] = 5.into();
    assert_eq!(d.press("恢复窗口和显示器…"), None);
    assert_eq!(d.press("保持遮挡"), None);
    d.press("恢复窗口和显示器…");
    d.state["capture_cover"]["now_ms"] = 3200.into();
    assert_eq!(
        d.press("确认恢复窗口和显示器"),
        Some(Edit::Release {
            group: Group::Screens,
            version: 2,
            gate: 3,
            revision: 5,
            seen_ms: 3200
        })
    );
    d.panel = Panel::default();
    assert!(d.frame(vec![]).0.iter().any(|(t, _)| t.contains("已遮挡")));
    assert!(d.panel.review.is_none());
}

#[test]
fn curtain_confirmation_closes_on_session_visit_standby_or_source_change() {
    for change in 0..8 {
        let mut d = Desk::new();
        d.state["capture_cover"]["mask"]["cameras"] = true.into();
        d.press("采集画面遮挡");
        d.press("恢复摄像头…");
        assert!(d.panel.review.is_some());
        match change {
            0 => d.session = "other".into(),
            1 => d.state["version"] = 3.into(),
            2 => d.gate = None,
            3 => d.gate = Some(8),
            4 => d.state["capture_cover"]["revision"] = 1.into(),
            5 => d.state["pending"] = true.into(),
            6 => d.state["capture_cover"]["unavailable"]["cameras"] = true.into(),
            _ => d.panel.review.as_mut().unwrap().started -= Duration::from_secs(11),
        }
        let (labels, edit) = d.frame(vec![]);
        assert!(d.panel.review.is_none() && edit.is_none());
        assert!(labels.iter().all(|(t, _)| t != "确认恢复摄像头"));
        d.state["capture_cover"] = Value::Null;
        assert!(d.frame(vec![]).0.is_empty());
    }
}

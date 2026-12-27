//! Draft-only navigation. Dragging edits the proposed time, releasing
//! the slider submits a single seek to the layer's existing decoder.
use crate::timecode::{position, timestamp};
use eframe::egui;
use orange_program::scene::media::{Clip, MediaFile, Playback, Trim};
use std::ops::Range;

#[derive(Default)]
pub(super) struct Panel(Option<Edit>);

struct Edit {
    owner: (u32, u32),
    file: MediaFile,
    trim: Trim,
    text: String,
    drag: Option<u64>,
    open: bool,
    error: Option<&'static str>,
}

fn locate(input: &str, range: &Range<u64>) -> Result<u64, &'static str> {
    let at = position(input)
        .ok()
        .flatten()
        .and_then(|ms| ms.checked_mul(48))
        .ok_or("请输入原片时间，例如 00:01:05.500")?;
    if !range.contains(&at) {
        return Err("时间须在播放区间内，不含出点");
    }
    Ok(at)
}

impl Panel {
    pub(super) fn retain(&mut self, scene: &orange_program::scene::Scene) {
        if self.0.as_ref().is_some_and(|d| {
            d.owner.0 != scene.id
                || !scene
                    .clips()
                    .any(|(id, c)| id == d.owner.1 && c.file == d.file && c.trim == d.trim)
        }) {
            self.0 = None
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        scene: u32,
        clip: &Clip,
        status: &Playback,
    ) -> Option<u64> {
        let range = status.source_range()?;
        let owner = (scene, status.layer);
        let first = range.start / 48;
        let last = (range.end - 1) / 48;
        let now = (status.source_position() / 48).clamp(first, last);
        let mut target = None;
        ui.push_id(("draft-seek", owner), |ui| {
            let active = self.0.as_mut().filter(|d| d.owner == owner);
            let mut value = active
                .as_deref()
                .and_then(|d| d.drag)
                .unwrap_or(now)
                .clamp(first, last);
            let mut open = active.as_deref().is_some_and(|d| d.open);
            let mut drag = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().slider_width = (ui.available_width() - 230.).clamp(110., 420.);
                let slider = ui
                    .add(egui::Slider::new(&mut value, first..=last).show_value(false))
                    .on_hover_text("松开后在原片时间定位并暂停。只影响草稿预览。");
                if slider.dragged() {
                    drag = Some(value);
                } else if slider.drag_stopped() || slider.changed() {
                    target = Some(value);
                }
                ui.monospace(timestamp(value));
                if ui
                    .small_button(if open {
                        "收起定位"
                    } else {
                        "精确定位…"
                    })
                    .clicked()
                {
                    open = !open
                }
            });
            if !open && drag.is_none() {
                if active.is_some() {
                    self.0 = None;
                }
                return;
            }
            if active.is_none() {
                self.0 = Some(Edit {
                    owner,
                    file: clip.file.clone(),
                    trim: clip.trim,
                    text: timestamp(value),
                    open,
                    drag: None,
                    error: None,
                });
            }
            let Some(edit) = self.0.as_mut() else { return };
            edit.drag = drag;
            edit.open = open;
            if !open {
                return;
            }
            ui.horizontal_wrapped(|ui| {
                for (label, ms) in [
                    ("到入点", first),
                    ("−1 秒", now.saturating_sub(1000).max(first)),
                    ("−40 ms", now.saturating_sub(40).max(first)),
                    ("+40 ms", now.saturating_add(40).min(last)),
                    ("+1 秒", now.saturating_add(1000).min(last)),
                    ("到末尾", last),
                ] {
                    if ui.small_button(label).clicked() {
                        target = Some(ms)
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("原片时间");
                let input = ui.add(
                    egui::TextEdit::singleline(&mut edit.text)
                        .desired_width(132.)
                        .char_limit(16),
                );
                if input.changed() {
                    edit.error = None
                }
                if ui.button("定位并暂停").clicked()
                    || (input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    match locate(&edit.text, &range) {
                        Ok(at) => target = Some(at / 48),
                        Err(e) => edit.error = Some(e),
                    }
                }
            });
            if let Some(ms) = target {
                edit.text = timestamp(ms);
                edit.error = None;
            }
            if let Some(e) = edit.error {
                ui.colored_label(ui.visuals().warn_fg_color, e);
            }
            ui.weak("只在草稿中定位。40 ms 为预览步长。要改变起播位置，请编辑播放区间。");
        });
        target.map(|ms| ms * 48)
    }
}

#[test]
fn original_timecodes_must_address_the_half_open_clip_range() {
    let span = 48_000..100_801;
    assert_eq!(locate("00:00:01", &span), Ok(48000));
    assert_eq!(locate("00:00:02.100", &span), Ok(100800));
    for bad in ["", "00:00:00.999", "00:00:02.101", "00:60:00", "-3"] {
        assert!(locate(bad, &span).is_err());
    }
    assert!(locate("00:00:02.100", &(48_000..100_800)).is_err());
}

#[cfg(test)]
mod interaction {
    use super::*;
    use eframe::egui::{Event, PointerButton, Pos2};
    use orange_program::scene::{
        Input, Scene,
        media::{Format, MediaFile},
    };
    use std::cell::RefCell;

    #[test]
    fn slider_only_seeks_on_release_and_text_uses_original_times() {
        let ctx = egui::Context::default();
        let mut clip = Clip::new(MediaFile {
            format: Format::Mp4,
            digest: "b".repeat(64),
        });
        clip.trim = Trim {
            start_ms: 1000,
            end_ms: Some(29000),
        };
        let status = Playback {
            fades: Default::default(),
            trim: clip.trim,
            file_duration: 32 * 48000,
            layer: 2,
            format: Format::Mp4,
            peak: 0,
            position: 48000,
            duration: 28 * 48000,
            paused: false,
            finished: false,
            loops: 0,
            buffering: false,
            audio: Default::default(),
            repeat: false,
            error: None,
            sends: None,
        };
        let state = RefCell::new(Panel::default());
        let draw = |events| {
            let mut signal = None;
            let output = ctx.run(
                egui::RawInput {
                    events,
                    focused: true,
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        egui::vec2(850., 450.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if let Some(at) = state.borrow_mut().show(ui, 1, &clip, &status) {
                            signal = Some(at);
                        }
                    });
                },
            );
            (signal, output)
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(vec![]);
        let from = Pos2::new(68., 17.);
        let to = Pos2::new(362., 17.);
        assert!(
            draw(vec![Event::PointerMoved(from), button(from, true)])
                .0
                .is_none()
        );
        for x in [140., 230., 320., to.x] {
            assert!(
                draw(vec![Event::PointerMoved(Pos2::new(x, 17.))])
                    .0
                    .is_none()
            );
        }
        let target = draw(vec![button(to, false)]).0.unwrap();
        assert!((20 * 48000..27 * 48000).contains(&target));
        assert!(draw(vec![]).0.is_none());

        let click = |title: &str| {
            let (_, render) = draw(vec![]);
            let p = render
                .shapes
                .iter()
                .find_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape
                        && t.galley.job.text == title
                    {
                        Some(t.visual_bounding_rect().center())
                    } else {
                        None
                    }
                })
                .expect("visible preview button");
            draw(vec![Event::PointerMoved(p), button(p, true)]);
            draw(vec![button(p, false)]).0
        };
        assert!(click("精确定位…").is_none());
        state.borrow_mut().0.as_mut().unwrap().text = "00:00:29".into();
        assert!(click("定位并暂停").is_none());
        assert!(state.borrow().0.as_ref().unwrap().error.is_some());
        state.borrow_mut().0.as_mut().unwrap().text = "00:00:23.321".into();
        assert_eq!(click("定位并暂停"), Some(23321 * 48));
        // A new edit of this layer must not inherit a prior scratch time.
        let mut different = clip.clone();
        different.trim.start_ms = 1500;
        let mut scene = Scene::new(1, "Desk".into());
        scene.add(Input::Pattern).unwrap();
        scene.add(Input::Media { clip: different }).unwrap();
        state.borrow_mut().retain(&scene);
        assert!(state.borrow().0.is_none());
    }
}

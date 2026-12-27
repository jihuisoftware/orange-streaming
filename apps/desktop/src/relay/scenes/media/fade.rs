use super::{Clip, Playback, egui};
use orange_program::scene::media::Fade;

fn curve(ui: &mut egui::Ui, fade: Fade, duration: u64, position: u64) {
    if duration < 2 || fade.off() {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(1.), 27.),
        egui::Sense::hover(),
    );
    let bounds = rect.shrink2(egui::vec2(0., 3.));
    let [a, b] = fade.lengths(duration);
    let x = |at: u64| {
        bounds.left() + bounds.width() * (at.min(duration - 1) as f32 / (duration - 1) as f32)
    };
    let paint = ui.painter();
    paint.rect_filled(rect, 3., ui.visuals().extreme_bg_color);
    paint.line_segment(
        [
            egui::pos2(x(position), rect.top()),
            egui::pos2(x(position), rect.bottom()),
        ],
        egui::Stroke::new(1_f32, ui.visuals().text_color()),
    );
    let path = [0, a, duration - 1 - b, duration - 1].map(|at| {
        egui::pos2(
            x(at),
            bounds.bottom() - bounds.height() * fade.opacity(at, duration) as f32 / 10_000.,
        )
    });
    paint.add(egui::Shape::line(
        path.to_vec(),
        egui::Stroke::new(2_f32, ui.visuals().hyperlink_color),
    ));
    if 48 * (u64::from(fade.in_ms) + u64::from(fade.out_ms)) > duration {
        ui.weak(format!(
            "按选段等比缩短为淡入 {:.1} ms、淡出 {:.1} ms",
            a as f64 / 48.,
            b as f64 / 48.
        ));
    }
}

fn row(ui: &mut egui::Ui, name: &str, fade: &mut Fade, duration: u64, position: u64) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(name);
        for (key, value) in [("淡入", &mut fade.in_ms), ("淡出", &mut fade.out_ms)] {
            ui.label(key);
            ui.add(
                egui::DragValue::new(value)
                    .speed(10.)
                    .range(0..=Fade::MAX_MS)
                    .suffix(" ms"),
            );
        }
        for ms in [500, 1000] {
            if ui.small_button(format!("两端 {ms} ms")).clicked() {
                *fade = Fade {
                    in_ms: ms,
                    out_ms: ms,
                };
            }
        }
        if ui.small_button(format!("清除{name}淡化")).clicked() {
            *fade = Fade::default();
        }
    });
    curve(ui, *fade, duration, position);
}

pub(super) fn controls(ui: &mut egui::Ui, clip: &mut Clip, reading: Option<&Playback>) {
    let (duration, position) = reading.map_or((0, 0), |p| {
        (
            p.source_range().map_or(0, |span| span.end - span.start),
            p.position,
        )
    });
    let title = if clip.fades.off() {
        "素材淡入淡出"
    } else {
        "素材淡入淡出 · 已设置"
    };
    egui::CollapsingHeader::new(title)
        .id_salt("edges")
        .show(ui, |ui| {
            row(ui, "声音", &mut clip.fades.audio, duration, position);
            if clip.file.format.video() {
                row(ui, "画面", &mut clip.fades.video, duration, position);
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("声音设置复制到画面").clicked() {
                        clip.fades.video = clip.fades.audio;
                    }
                    if ui.small_button("画面设置复制到声音").clicked() {
                        clip.fades.audio = clip.fades.video;
                    }
                });
                ui.weak("画面和附带字幕一起淡化，透出下方图层。画面淡出后不会保留尾帧。");
            }
            ui.weak("每端最多 60 秒，0 表示关闭。以选段为准，每次循环重新淡化，暂停时保持位置。");
        });
}

pub(super) fn status(ui: &mut egui::Ui, p: &Playback) {
    for (name, f) in [("声音", p.fades.audio), ("画面", p.fades.video)] {
        if !f.off() {
            ui.weak(format!("{name}淡入 {} / 淡出 {} ms", f.in_ms, f.out_ms));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::scene::media::{Format, MediaFile};
    #[test]
    fn editing_both_edges_and_copying_does_not_change_the_source_or_routes() {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut clip = Clip::new(MediaFile {
            format: Format::Mp4,
            digest: "a".repeat(64),
        });
        let original = clip.clone();
        let draw = |clip: &mut Clip, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440., 670.),
                    )),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| controls(ui, clip, None));
                },
            )
        };
        let click = |clip: &mut Clip, title: &str| {
            draw(clip, vec![]);
            let pos = draw(clip, vec![])
                .shapes
                .into_iter()
                .find_map(|s| {
                    if let egui::Shape::Text(t) = s.shape
                        && t.galley.job.text == title
                    {
                        return Some(t.visual_bounding_rect().center());
                    }
                    None
                })
                .unwrap_or_else(|| panic!("missing {title}"));
            for pressed in [true, false] {
                draw(
                    clip,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
        };
        click(&mut clip, "素材淡入淡出");
        click(&mut clip, "两端 500 ms");
        assert_eq!(
            clip.fades.audio,
            Fade {
                in_ms: 500,
                out_ms: 500
            }
        );
        assert!(clip.fades.video.off());
        click(&mut clip, "声音设置复制到画面");
        assert_eq!(clip.fades.video, clip.fades.audio);
        click(&mut clip, "清除声音淡化");
        assert!(!clip.fades.video.off());
        click(&mut clip, "清除画面淡化");
        assert_eq!(clip, original);
    }
}

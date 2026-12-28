//! Palette controls are local to the manual panel or rehearsal window.
//! Only complete sRGB triples are applied to a transition.
use eframe::egui;
use orange_program::scene::transition::{Effect, Palette};

const PRESETS: [(&str, Palette); 4] = [
    ("桔橙", Palette::ORANGE),
    (
        "深海",
        Palette {
            main: [16, 50, 85],
            accent: [48, 224, 199],
        },
    ),
    (
        "浆果",
        Palette {
            main: [155, 30, 86],
            accent: [255, 179, 192],
        },
    ),
    (
        "墨金",
        Palette {
            main: [32, 36, 44],
            accent: [228, 190, 98],
        },
    ),
];

pub(super) struct Editor {
    palette: Palette,
}
impl Default for Editor {
    fn default() -> Self {
        Self {
            palette: Palette::ORANGE,
        }
    }
}
fn parse(s: &str) -> Option<[u8; 3]> {
    let s = s.trim();
    let value = s.strip_prefix('#').unwrap_or(s);
    if value.len() != 6 || !value.bytes().all(|v| v.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(value, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

fn channel(ui: &mut egui::Ui, name: &str, chip: &mut [u8; 3]) {
    ui.label(name);
    ui.color_edit_button_srgb(chip);
    // Playlist rows rebuild their controls every frame. Keep incomplete
    // edits with the focused widget, never in the serialised scene.
    let id = ui.make_persistent_id(("transition-rgb", name));
    let draft = id.with("edit");
    let saved = ui.data_mut(|data| data.remove_temp::<([u8; 3], String)>(draft));
    let [r, g, b] = *chip;
    let mut code = saved
        .filter(|(c, _)| c == chip && ui.memory(|m| m.has_focus(id)))
        .map(|(_, text)| text)
        .unwrap_or_else(|| format!("#{r:02X}{g:02X}{b:02X}"));
    let field = ui
        .add(
            egui::TextEdit::singleline(&mut code)
                .id(id)
                .desired_width(75.)
                .font(egui::TextStyle::Monospace),
        )
        .on_hover_text("输入六位十六进制色值，例如 #F26921。输入完整后生效。");
    if let Some(rgb) = parse(&code) {
        if field.changed() {
            *chip = rgb;
        }
    } else if field.has_focus() {
        ui.colored_label(ui.visuals().warn_fg_color, "需要 6 位色值");
    }
    if field.has_focus() {
        ui.data_mut(|data| data.insert_temp(draft, (*chip, code)));
    }
}
impl Editor {
    pub(super) fn sync(&mut self, effect: Effect) {
        if let Effect::FadeColor(main) = effect {
            self.palette.main = main;
        } else if let Some(p) = effect.palette() {
            self.palette = p;
        }
    }
    pub(super) fn choose(&self, kind: Effect) -> Effect {
        kind.with_palette(self.palette)
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, effect: &mut Effect) {
        if effect.palette().is_none() {
            return;
        }
        let single = matches!(effect, Effect::FadeColor(_));
        ui.vertical(|ui| {
            ui.horizontal_wrapped(|ui| {
                channel(ui, "主色", &mut self.palette.main);
                if !single {
                    channel(ui, "前缘", &mut self.palette.accent);
                    if ui.small_button("对调").clicked() {
                        std::mem::swap(&mut self.palette.main, &mut self.palette.accent);
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.weak("配色");
                for (label, p) in PRESETS {
                    if ui
                        .selectable_label(
                            self.palette.main == p.main
                                && (single || self.palette.accent == p.accent),
                            label,
                        )
                        .clicked()
                    {
                        self.palette = p;
                    }
                }
            });
        });
        *effect = effect.with_palette(self.palette);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typing_in_a_rebuilt_playlist_row_only_applies_the_completed_rgb() {
        let ctx = egui::Context::default();
        let mut rgb = [3, 4, 5];
        let mut frame = |focus, events| {
            let _ = ctx.run(
                egui::RawInput {
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if focus {
                            let id = ui.make_persistent_id(("transition-rgb", "主色"));
                            ui.memory_mut(|m| m.request_focus(id));
                        }
                        channel(ui, "主色", &mut rgb);
                    });
                },
            );
            rgb
        };
        frame(true, vec![]);
        let select_all = egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        assert_eq!(
            frame(false, vec![select_all, egui::Event::Text("#1".into())]),
            [3, 4, 5]
        );
        for digit in ["2", "a", "b", "c"] {
            assert_eq!(
                frame(false, vec![egui::Event::Text(digit.into())]),
                [3, 4, 5]
            );
        }
        assert_eq!(
            frame(false, vec![egui::Event::Text("d".into())]),
            [18, 171, 205]
        );
    }
    #[test]
    fn parse_only_complete_rgb_values() {
        assert_eq!(parse(" #aB3901 "), Some([171, 57, 1]));
        assert_eq!(parse("00ffff"), Some([0, 255, 255]));
        for wrong in [
            "#123",
            "01ff",
            "##000000",
            "red",
            "ff00ff11",
            "＃000000",
            "0000é",
            "ff 033",
        ] {
            assert!(parse(wrong).is_none());
        }
    }
    #[test]
    fn the_colour_survives_direction_changes_and_loading_a_step_replaces_it() {
        let mut editor = Editor::default();
        editor.sync(Effect::SweepRight(PRESETS[2].1));
        assert_eq!(
            editor.choose(Effect::SweepLeft(Palette::ORANGE)),
            Effect::SweepLeft(PRESETS[2].1)
        );
        assert_eq!(
            editor.choose(Effect::FadeColor([0; 3])),
            Effect::FadeColor(PRESETS[2].1.main)
        );
        editor.sync(Effect::FadeColor([3, 7, 15]));
        assert_eq!(
            editor.choose(Effect::DiamondOpen(Palette::ORANGE)),
            Effect::DiamondOpen(Palette {
                main: [3, 7, 15],
                accent: PRESETS[2].1.accent
            })
        );
        assert_eq!(editor.choose(Effect::Dissolve), Effect::Dissolve);
    }
}

//! Shared approved-material selector for comment and operator drafts.
use super::{Catalog, Picks, egui};

pub(super) fn choose(slots: &mut Vec<u8>, slot: u8) {
    if slots.contains(&slot) {
        slots.retain(|&v| v != slot);
    } else if slots.len() < Picks::LIMIT {
        slots.push(slot);
    }
}

pub(in crate::production::chat) fn show(
    ui: &mut egui::Ui,
    question: &str,
    library: &Catalog,
    slots: &mut Vec<u8>,
    filter: &mut String,
) {
    let hints = library.lookup(question, None);
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(filter)
                .desired_width(210.)
                .hint_text("搜索编号、名称、别名或事实")
                .char_limit(128),
        );
        ui.label(format!("已选 {} / {}", slots.len(), Picks::LIMIT));
        if ui.small_button("清除选择").clicked() {
            slots.clear();
        }
    });
    let query = filter.trim().to_lowercase();
    let mut choices = library
        .cards
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            c.approved
                && (query.is_empty()
                    || [&c.code, &c.title, &c.aliases, &c.facts]
                        .iter()
                        .any(|v| v.to_lowercase().contains(&query)))
        })
        .map(|(i, c)| {
            (
                hints
                    .iter()
                    .position(|h| h.code == c.code)
                    .unwrap_or(usize::MAX),
                i as u8,
                c,
            )
        })
        .collect::<Vec<_>>();
    choices.sort_by_key(|(rank, _, _)| *rank);
    if choices.is_empty() {
        ui.weak("没有符合条件的已审核资料");
    }
    egui::ScrollArea::vertical()
        .id_salt("source-list")
        .max_height(162.)
        .show(ui, |ui| {
            for (rank, slot, c) in choices {
                ui.push_id(slot, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let mut selected = slots.contains(&slot);
                        if ui
                            .add_enabled(
                                selected || slots.len() < Picks::LIMIT,
                                egui::Checkbox::new(
                                    &mut selected,
                                    format!("{} · {} · {}", c.kind.label(), c.code, c.title),
                                ),
                            )
                            .on_hover_text(&c.facts)
                            .changed()
                        {
                            choose(slots, slot);
                        }
                        if rank != usize::MAX {
                            ui.strong("相关");
                        }
                    })
                });
            }
        });
    // Always include the final list, even when the search hides a checked row.
    if !slots.is_empty() {
        let mut remove = None;
        egui::ScrollArea::vertical()
            .max_height(172.)
            .id_salt("source-check")
            .show(ui, |ui| {
                for &slot in slots.iter() {
                    let Some(card) = library.cards.get(usize::from(slot)).filter(|c| c.approved)
                    else {
                        continue;
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!("已选 · {} · {}", card.code, card.title));
                        if ui.small_button("移除").clicked() {
                            remove = Some(slot);
                        }
                    });
                    ui.label(&card.facts);
                }
            });
        if let Some(slot) = remove {
            choose(slots, slot);
        }
    }
}

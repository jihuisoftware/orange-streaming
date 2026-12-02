use crate::room::{Room, RoomStore};
use eframe::egui;
use orange_program::{
    materials::{Card, Catalog, Type},
    rundown::{Kind, Rundown, Segment},
};
use std::io::{Read, Write};
const TEMPLATE: &[u8] = include_bytes!("../../../../assets/templates/room-materials.csv");

#[derive(Default)]
pub struct Materials {
    index: usize,
    status: String,
    undo: Option<(usize, Card)>,
}
impl Materials {
    pub fn show(&mut self, ui: &mut egui::Ui, store: &mut RoomStore, room: &mut Room) {
        let catalog = &mut room.rundown.materials;
        let mut changed = false;
        let mut add_segment = None;
        ui.label("审核后，资料可供本房间的角色问答引用。修改已审核内容会将该条资料转回草稿。");
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    catalog.cards.len() < Catalog::MAX,
                    egui::Button::new("新建资料"),
                )
                .clicked()
            {
                let n = (1..)
                    .find(|n| {
                        !catalog
                            .cards
                            .iter()
                            .any(|c| c.code.eq_ignore_ascii_case(&format!("ITEM-{n}")))
                    })
                    .unwrap();
                catalog.cards.push(Card {
                    code: format!("ITEM-{n}"),
                    ..Default::default()
                });
                self.index = catalog.cards.len() - 1;
                changed = true;
            }
            if ui.button("导入 CSV").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("UTF-8 CSV", &["csv"])
                    .pick_file()
            {
                let imported = (|| -> orange_avatar::Result<_> {
                    let mut bytes = Vec::new();
                    std::fs::File::open(path)?
                        .take(256 * 1024 + 1)
                        .read_to_end(&mut bytes)?;
                    Ok(catalog.import_csv(&bytes)?)
                })();
                match imported {
                    Ok(count) => {
                        if count > 0 {
                            self.index = catalog.cards.len() - count;
                            changed = true;
                        }
                        self.status = format!("已导入 {count} 条待审核资料");
                    }
                    Err(e) => self.status = format!("导入失败：{e}"),
                }
            }
            if ui.button("保存 CSV 模板").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("CSV", &["csv"])
                    .set_file_name("直播资料模板.csv")
                    .save_file()
            {
                let saved = (|| -> orange_avatar::Result<()> {
                    if !path
                        .extension()
                        .is_some_and(|v| v.eq_ignore_ascii_case("csv"))
                    {
                        return Err("请选择 CSV 文件".into());
                    }
                    let mut file =
                        tempfile::NamedTempFile::new_in(path.parent().ok_or("缺少保存目录")?)?;
                    file.write_all(b"\xef\xbb\xbf")?;
                    file.write_all(TEMPLATE)?;
                    file.as_file().sync_all()?;
                    file.persist(path)?;
                    Ok(())
                })();
                self.status = match saved {
                    Ok(()) => "模板已保存".into(),
                    Err(e) => format!("保存失败：{e}"),
                };
            }
            if ui
                .add_enabled(
                    self.undo.is_some() && catalog.cards.len() < Catalog::MAX,
                    egui::Button::new("撤销移除"),
                )
                .clicked()
                && let Some((i, c)) = self.undo.take()
            {
                self.index = i.min(catalog.cards.len());
                catalog.cards.insert(self.index, c);
                changed = true;
            }
        });
        ui.separator();
        self.index = self.index.min(catalog.cards.len().saturating_sub(1));
        ui.columns(2, |columns| {
            for (i, c) in catalog.cards.iter().enumerate() {
                columns[0].selectable_value(
                    &mut self.index,
                    i,
                    format!(
                        "{}　{}　{}",
                        c.kind.label(),
                        if c.title.is_empty() {
                            &c.code
                        } else {
                            &c.title
                        },
                        if c.approved { "已审核" } else { "待审核" }
                    ),
                );
            }
            if let Some(c) = catalog.cards.get_mut(self.index) {
                let ui = &mut columns[1];
                let mut edited = false;
                ui.label("资料编号");
                edited |= ui
                    .add(egui::TextEdit::singleline(&mut c.code).char_limit(64))
                    .changed();
                ui.horizontal(|ui| {
                    edited |= ui
                        .selectable_value(&mut c.kind, Type::Product, "商品")
                        .changed();
                    edited |= ui
                        .selectable_value(&mut c.kind, Type::Knowledge, "知识")
                        .changed();
                });
                ui.label("名称");
                edited |= ui
                    .add(egui::TextEdit::singleline(&mut c.title).char_limit(80))
                    .changed();
                ui.label("别名（逗号分隔）");
                edited |= ui
                    .add(egui::TextEdit::singleline(&mut c.aliases).char_limit(180))
                    .changed();
                ui.label("问答可引用的事实");
                edited |= ui
                    .add(
                        egui::TextEdit::multiline(&mut c.facts)
                            .desired_width(f32::INFINITY)
                            .desired_rows(4)
                            .char_limit(800),
                    )
                    .changed();
                ui.label("播报话术");
                edited |= ui
                    .add(
                        egui::TextEdit::multiline(&mut c.script)
                            .desired_width(f32::INFINITY)
                            .desired_rows(3)
                            .char_limit(2000),
                    )
                    .changed();
                if edited {
                    c.approved = false;
                    changed = true;
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !c.code.trim().is_empty()
                                && !c.title.trim().is_empty()
                                && !c.facts.trim().is_empty(),
                            egui::Button::new(if c.approved {
                                "撤回审核"
                            } else {
                                "审核通过"
                            }),
                        )
                        .clicked()
                    {
                        c.approved = !c.approved;
                        changed = true;
                    }
                    if ui
                        .add_enabled(
                            c.approved
                                && !c.script.trim().is_empty()
                                && room.rundown.items.len() < Rundown::MAX,
                            egui::Button::new("将话术加入节目单"),
                        )
                        .clicked()
                    {
                        add_segment = Some(Segment {
                            kind: if c.kind == Type::Product {
                                Kind::Product
                            } else {
                                Kind::Narration
                            },
                            title: c.title.clone(),
                            text: c.script.clone(),
                        });
                    }
                });
                if ui.button("移除本条资料").clicked() {
                    self.undo = Some((self.index, catalog.cards.remove(self.index)));
                    changed = true;
                }
            } else {
                columns[0].label("可以逐条添加资料，也可从模板批量导入。");
            }
        });
        if let Some(segment) = add_segment {
            room.rundown.items.push(segment);
            changed = true;
        }
        if changed {
            self.status = match store.save(room) {
                Ok(()) => format!("已保存 · 草稿版本 {}", room.revision),
                Err(e) => format!("未保存：{e}"),
            };
        }
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
    }
}

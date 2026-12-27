//! An operator can inspect a frozen booking in another room of this team.
//! Reading the index or a script never writes the destination room.
use crate::programme::reuse::Review;
use eframe::egui;
use orange_program::team::{
    Action, RoomSummary,
    versions::{Edition, PAGE, Page},
};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Panel {
    source: Option<i64>,
    page: Option<Page>,
    request: Option<Request>,
}
enum Request {
    Page(Option<i64>),
    Script(i64),
}

impl Panel {
    fn list(&mut self, room: i64, before: Option<i64>) -> Action {
        self.source = Some(room);
        self.request = Some(Request::Page(before));
        Action::ProgrammeVersions { room, before }
    }
    fn select(&mut self, room: i64, show: i64) -> Action {
        self.request = Some(Request::Script(show));
        Action::ProgrammeVersion { room, show }
    }
    pub(super) fn accept(&mut self, page: Page) -> bool {
        let Some(Request::Page(before)) = self.request.take() else {
            return false;
        };
        if self.source != Some(page.room)
            || page.before != before
            || page.entries.len() > PAGE
            || (page.more && page.entries.len() != PAGE)
            || page.entries.iter().any(|e| {
                e.show <= 0
                    || e.revision <= 0
                    || before.is_some_and(|b| e.show >= b)
                    || (!e.opening && e.segments == 0)
                    || e.segments > orange_program::rundown::Rundown::MAX
            })
            || page
                .entries
                .windows(2)
                .any(|pair| pair[0].show <= pair[1].show)
        {
            return false;
        }
        self.page = Some(page);
        true
    }
    pub(super) fn review(&mut self, edition: Edition) -> Option<Review> {
        let Some(Request::Script(show)) = self.request.take() else {
            return None;
        };
        let page = self.page.as_ref()?;
        let entry = page.entries.iter().find(|v| v.show == show)?;
        if edition.room != page.room
            || Some(page.room) != self.source
            || edition.show != show
            || edition.revision != entry.revision
            || edition.script.items.len() != entry.segments
            || edition.script.opening.trim().is_empty() == entry.opening
            || !edition.script.valid_source()
        {
            return None;
        }
        Some(Review::new(
            format!(
                "房间 #{} · 场次 #{} · 版本 {} · {}",
                page.room, show, entry.revision, entry.title
            ),
            edition.script,
        ))
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        rooms: &[RoomSummary],
        target: i64,
    ) -> Option<Action> {
        let mut op = None;
        ui.collapsing("从团队排期复用节目", |ui| {
            ui.weak("选择来源房间，核对排期时保存的台词和动作。这里也包括已取消的排期。");
            let mut source = self.source.unwrap_or(target);
            let title = rooms
                .iter()
                .find(|r| r.id == source)
                .map_or("当前房间", |r| r.title.as_str());
            egui::ComboBox::from_label("来源房间")
                .selected_text(format!("{title} · #{source}"))
                .show_ui(ui, |ui| {
                    for room in rooms {
                        ui.selectable_value(
                            &mut source,
                            room.id,
                            format!("{} · #{}", room.title, room.id),
                        );
                    }
                });
            if self.source != Some(source) {
                self.page = None;
                self.source = Some(source);
                self.request = None;
            }
            if ui.button("读取最新节目版本").clicked() {
                op = Some(self.list(source, None));
            }
            let Some(page) = &self.page else { return };
            if page.entries.is_empty() {
                ui.weak("此页没有可复用的节目。");
            }
            let mut chosen = None;
            egui::ScrollArea::vertical()
                .id_salt("booked-versions")
                .max_height(225.)
                .show(ui, |ui| {
                    for entry in &page.entries {
                        ui.push_id(entry.show, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if ui.small_button("核对版本").clicked() {
                                    chosen = Some(entry.show);
                                }
                                let opening = if entry.opening { "开场词和 " } else { "" };
                                ui.label(format!(
                                    "#{} · {} · 版本 {} · {opening}{} 段 · {} · {}",
                                    entry.show,
                                    entry.title,
                                    entry.revision,
                                    entry.segments,
                                    super::calendar::state(&entry.state),
                                    super::calendar::local_time(entry.starts)
                                ));
                            });
                        });
                    }
                });
            if let Some(show) = chosen {
                op = Some(self.select(source, show));
            } else if page.more
                && let Some(last) = page.entries.last()
                && ui.button("更早的节目版本").clicked()
            {
                op = Some(self.list(source, Some(last.show)));
            }
        });
        op
    }
}

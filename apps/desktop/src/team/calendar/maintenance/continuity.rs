//! Display whole-show suggestions only while the parent snapshot is fresh.
use super::{Entry, Report, egui};
use orange_program::team::maintenance::{Continuity, Suggestion};

#[derive(Default, Clone, Copy, Hash, PartialEq, Eq)]
pub(super) enum Filter {
    #[default]
    All,
    Issues,
    Changes,
}
#[derive(Default)]
pub(super) struct View {
    expanded: bool,
    pub(super) filter: Filter,
}

fn plan(report: &Report) -> Option<&Continuity> {
    report.coverage.as_ref()?.continuity.as_ref()
}

fn changed(entry: &Entry, target: &Suggestion) -> bool {
    entry
        .suggestion
        .as_ref()
        .is_some_and(|old| old.node != target.node)
}

impl View {
    pub(super) fn show(&mut self, ui: &mut egui::Ui, report: &Report) -> bool {
        let Some(summary) = report.coverage.as_ref() else {
            return false;
        };
        if summary.peak_demand == 0 {
            return false;
        }
        let Some(plan) = plan(report) else {
            ui.weak("服务未提供整场分配，请逐场核对。");
            return false;
        };
        let conflicts: usize = plan.conflicts.iter().map(Vec::len).sum();
        let changes = plan
            .placements
            .iter()
            .filter(|p| {
                report
                    .entries
                    .iter()
                    .any(|e| e.show == p.show && changed(e, &p.target))
            })
            .count();
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.expanded, "查看整场分配");
            ui.label(format!("整场可安排 {} 场", plan.placements.len()));
            if conflicts > 0 {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("{} 组冲突，涉及 {conflicts} 场", plan.conflicts.len()),
                );
            }
            if !plan.unresolved.is_empty() {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("{} 场未算定", plan.unresolved.len()),
                );
            }
            if changes > 0 {
                ui.label(format!("{changes} 场在播建议有调整"));
            }
        });
        if !self.expanded {
            return false;
        }
        ui.weak("仅核对未来 24 小时内的时段。交接后每场保持同一节点，前一场结束时可复用。此方案不预留节点。");
        if conflicts > 0 {
            ui.weak("同组场次无法全部固定在可用节点上。可错开排期、增加备用节点或调整维护时间。");
        }
        if !plan.unresolved.is_empty() {
            ui.weak("计算达到上限，未算定的场次请人工核对。");
        }
        if summary.excluded > 0 {
            ui.weak(format!(
                "另有 {} 场未参与分配，请逐场核对。",
                summary.excluded
            ));
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.filter, Filter::All, "全部场次");
            if conflicts > 0 || !plan.unresolved.is_empty() {
                ui.selectable_value(&mut self.filter, Filter::Issues, "冲突与未算定");
            }
            if changes > 0 {
                ui.selectable_value(&mut self.filter, Filter::Changes, "只看在播差异");
            }
        });
        true
    }
    pub(super) fn includes(&self, report: &Report, entry: &Entry) -> bool {
        let Some(plan) = plan(report) else {
            return false;
        };
        match self.filter {
            Filter::All => true,
            Filter::Issues => {
                plan.unresolved.contains(&entry.show)
                    || plan
                        .conflicts
                        .iter()
                        .any(|group| group.contains(&entry.show))
            }
            Filter::Changes => plan
                .placements
                .iter()
                .any(|p| p.show == entry.show && changed(entry, &p.target)),
        }
    }
}
pub(super) fn describe(ui: &mut egui::Ui, report: &Report, entry: &Entry) {
    let Some(plan) = plan(report) else {
        return;
    };
    if let Some(p) = plan.placements.iter().find(|p| p.show == entry.show) {
        let node = &p.target;
        if let Some(old) = &entry.suggestion
            && changed(entry, node)
        {
            ui.weak(format!("原在播建议 {} · 节点 #{}", old.name, old.node));
        }
        ui.strong(format!("整场建议 {} · 节点 #{}", node.name, node.node));
        if entry.with_model.is_some() && !node.with_model {
            ui.weak("此节点未确认优先模型。");
        }
    } else if let Some(index) = plan.conflicts.iter().position(|g| g.contains(&entry.show)) {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!(
                "整场冲突组 {} · 当前可选 {} 个节点",
                index + 1,
                entry.alternatives
            ),
        );
        if entry.alternatives == 0 {
            super::describe(ui, entry);
        }
    } else if plan.unresolved.contains(&entry.show) {
        ui.weak("整场分配未算定，请人工核对。");
    } else {
        ui.weak("未参与整场分配。");
    }
}

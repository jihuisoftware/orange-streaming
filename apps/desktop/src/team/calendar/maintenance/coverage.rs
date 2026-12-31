//! Browse the shortfalls in a single fresh maintenance snapshot.
use super::{Report, egui, local_time};
use orange_program::team::maintenance::Gap;

#[derive(Default)]
pub(super) struct View {
    index: usize,
    only: bool,
}

impl View {
    pub(super) fn show<'a>(&mut self, ui: &mut egui::Ui, report: &'a Report) -> Option<&'a Gap> {
        let Some(plan) = report.coverage.as_ref() else {
            ui.weak("服务未提供重叠时段检查，请逐场核对。");
            return None;
        };
        if plan.excluded > 0 {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "另有 {} 场未计入时段检查，请单独核对启动、停止、失联或迁移状态。",
                    plan.excluded
                ),
            );
        }
        if plan.peak_demand == 0 {
            return None;
        }
        ui.strong(format!(
            "未来 24 小时 · 最多同时 {} 场 · {} 个时段有独立节点缺口",
            plan.peak_demand,
            plan.gaps.len()
        ));
        ui.weak(
            "按时段分别计算，每台节点只计一次。各段都有可用节点，仍可能无法在整场使用同一节点。",
        );
        if plan.gaps.is_empty() {
            return None;
        }
        self.index = self.index.min(plan.gaps.len() - 1);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(self.index > 0, egui::Button::new("上一时段"))
                .clicked()
            {
                self.index = self.index.saturating_sub(1);
            }
            if ui
                .add_enabled(
                    self.index + 1 < plan.gaps.len(),
                    egui::Button::new("下一时段"),
                )
                .clicked()
            {
                self.index += 1;
            }
            if ui.button("最大缺口").clicked() {
                self.index = plan
                    .gaps
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, g)| (g.missing, std::cmp::Reverse(g.starts)))
                    .map_or(0, |(i, _)| i);
            }
            ui.checkbox(&mut self.only, "只看相关场次");
        });
        let gap = &plan.gaps[self.index];
        ui.label(format!(
            "时段 {} / {} · {} 至 {}",
            self.index + 1,
            plan.gaps.len(),
            local_time(gap.starts),
            local_time(gap.ends)
        ));
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!(
                "同时 {} 场，按在播建议还缺 {} 个独立节点，其中 {} 场没有候选节点。",
                gap.demand, gap.missing, gap.without_candidate
            ),
        );
        if gap.minimum_missing < gap.missing {
            ui.label(format!(
                "若重新分配在播建议，本时段最少还缺 {} 个。请在迁移前调整计划。",
                gap.minimum_missing
            ));
        }
        if gap.missing > gap.without_candidate {
            ui.weak("有场次共用候选节点。可错开排期、增加可用节点或分批维护。相关场次包含占用候选的场次。");
        }
        self.only.then_some(gap)
    }
}

//! Expand wall-clock recurrences on the operator's desktop. The service
//! receives exact start instants, including any local offset changes.
use super::{Action, Local, TimeZone, check, egui, local_time, preflight, series};
use chrono::{Days, NaiveDateTime};
use std::time::Instant;

pub(super) struct Panel {
    enabled: bool,
    weekly: bool,
    count: usize,
    waiting: Option<(series::Plan, Instant)>,
    result: Option<(series::Report, Instant)>,
    sent: Option<(series::Plan, String)>,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            enabled: false,
            weekly: false,
            count: 3,
            waiting: None,
            result: None,
            sent: None,
        }
    }
}

fn expand(
    first: NaiveDateTime,
    count: usize,
    weekly: bool,
    resolve: impl Fn(NaiveDateTime) -> Option<i64>,
) -> Result<Vec<i64>, String> {
    (1..count)
        .map(|i| {
            let days = Days::new(i as u64 * if weekly { 7 } else { 1 });
            first
                .checked_add_days(days)
                .and_then(&resolve)
                .ok_or_else(|| format!("第 {} 场的本机时间不存在或重复，请调整开播时间。", i + 1))
        })
        .collect()
}

fn make_plan(
    first: Option<preflight::Request>,
    count: usize,
    weekly: bool,
    prefer_model: bool,
) -> Result<series::Plan, String> {
    let first = first.ok_or("请输入有效且唯一的首场本机时间。")?;
    if !first.model.is_empty() && !preflight::valid_model(&first.model) {
        return Err("请填写有效的本地模型标签，或留空。".into());
    }
    let local = Local
        .timestamp_opt(first.start, 0)
        .single()
        .ok_or("首场时间无效。")?;
    let following = expand(local.naive_local(), count, weekly, |t| {
        Local
            .from_local_datetime(&t)
            .single()
            .map(|v| v.timestamp())
    })?;
    let plan = series::Plan {
        first,
        following,
        prefer_model,
    };
    if !plan.valid() {
        return Err("场次之间有重叠，请缩短直播时长或改为每周。".into());
    }
    Ok(plan)
}

pub(super) fn receipt(ui: &mut egui::Ui, r: &series::Receipt, cal: &super::Calendar) {
    ui.collapsing(
        format!("最近提交的重复排期 · {} 场", r.ids.len()),
        |ui| {
            for (i, id) in r.ids.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("第 {} 场 · #{id}", i + 1));
                    if let Some(show) = cal.shows.iter().find(|s| s.id == *id) {
                        ui.label(format!(
                            "{} · {}",
                            local_time(show.starts),
                            super::state(&show.state)
                        ));
                    } else {
                        ui.weak("未在当前排期列表中");
                    }
                    if r.budget_warnings.contains(id) {
                        ui.colored_label(ui.visuals().warn_fg_color, "提交时触发预算提醒");
                    }
                });
            }
        },
    );
}

impl Panel {
    pub fn invalidate(&mut self) {
        self.result = None;
        self.waiting = None;
    }
    pub fn receive(&mut self, report: series::Report) -> bool {
        let Some((plan, at)) = self.waiting.take() else {
            return false;
        };
        if !report.matches(&plan) {
            return false;
        }
        self.result = Some((report, at));
        true
    }
    pub fn options(&mut self, ui: &mut egui::Ui, immediate: bool) -> bool {
        if immediate {
            self.enabled = false;
        } else {
            ui.checkbox(&mut self.enabled, "重复排期");
        }
        if !self.enabled {
            self.invalidate();
            self.sent = None;
            return false;
        }
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.weekly, false, "每天");
            ui.radio_value(&mut self.weekly, true, "每周");
            ui.label("含首场");
            ui.add(
                egui::DragValue::new(&mut self.count)
                    .range(2..=series::LIMIT)
                    .suffix(" 场"),
            );
        });
        ui.weak("各场按本机日历的相同时间开始。统一提交，每场可单独取消。");
        true
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        first: Option<preflight::Request>,
        prefer: bool,
        valid_scene: bool,
        status: &mut String,
    ) -> Option<Action> {
        let plan = match make_plan(first, self.count, self.weekly, prefer) {
            Ok(p) => p,
            Err(e) => {
                self.invalidate();
                self.sent = None;
                ui.colored_label(ui.visuals().warn_fg_color, e);
                return None;
            }
        };
        if self.waiting.as_ref().is_some_and(|(p, _)| *p != plan)
            || self.result.as_ref().is_some_and(|(r, _)| !r.matches(&plan))
        {
            self.invalidate();
        }
        if self.sent.as_ref().is_some_and(|(p, _)| *p != plan) {
            self.sent = None;
        }
        let mut op = None;
        if ui.button("检查全部场次").clicked() {
            self.invalidate();
            self.waiting = Some((plan.clone(), Instant::now()));
            op = Some(Action::CheckSeries { plan: plan.clone() });
        }
        let mut clear = false;
        if let Some((r, at)) = &self.result {
            clear = r.clear();
            if clear {
                ui.strong(format!(
                    "{} 场未发现时段或预算限制 · 已保存版本 {}",
                    self.count, plan.first.revision
                ));
            } else {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "存在冲突，整批暂不能提交。请调整后重新检查。",
                );
            }
            let warn = ui.visuals().warn_fg_color;
            if r.first.ready_workers() == 0 {
                ui.colored_label(warn, "当前没有可立即执行的匹配节点，请展开详情核对。");
            }
            if r.first.incomplete_storage() {
                ui.colored_label(warn, "已存素材不完整，请先核对团队素材库。");
            }
            if at.elapsed().as_secs() >= 15 {
                ui.colored_label(warn, "检查已超过 15 秒，请重新核对节点和时段。");
            }
            ui.collapsing("首场与执行端详情", |ui| {
                check::show_report(ui, &r.first, at.elapsed())
            });
            ui.label(format!(
                "预计共增加 {} 分 · 每场独立计费，预算按开播时所在的 UTC 月计算",
                r.later
                    .iter()
                    .fold(r.first.estimate.additional_fen, |n, s| n
                        .saturating_add(s.estimate.additional_fen))
            ));
        }
        egui::ScrollArea::vertical()
            .id_salt("series-times")
            .max_height(215.)
            .show(ui, |ui| {
                for (i, start) in plan.starts().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "{} · {} 至 {}",
                            i + 1,
                            local_time(start),
                            local_time(start + plan.first.duration_secs)
                        ));
                        if let Some((report, _)) = &self.result {
                            let (peak, issues, estimate) = if i == 0 {
                                (
                                    report.first.peak,
                                    &report.first.issues,
                                    &report.first.estimate,
                                )
                            } else {
                                let s = &report.later[i - 1];
                                (s.peak, &s.issues, &s.estimate)
                            };
                            ui.weak(format!(
                                "已有并发 {peak}/{} · {} 预计累计 {} 分",
                                report.first.capacity,
                                estimate.month,
                                estimate
                                    .committed_fen
                                    .saturating_add(estimate.additional_fen)
                            ));
                            if estimate.over() && !estimate.deny_over_budget {
                                ui.colored_label(ui.visuals().warn_fg_color, "超出预算，仅提醒");
                            }
                            for issue in issues {
                                ui.colored_label(ui.visuals().warn_fg_color, check::issue(*issue));
                            }
                        }
                    });
                }
            });
        if let Some((_, id)) = &self.sent {
            ui.weak("重试将核对原批次。若上次未提交成功，将再次申请全部场次。");
            if ui
                .add_enabled(valid_scene, egui::Button::new("重试原批次"))
                .clicked()
            {
                return Some(Action::BookSeries {
                    plan,
                    request_id: id.clone(),
                });
            }
        } else if clear {
            ui.weak("检查不占用时段。提交时重新检查，任一场无法预留则整批取消。");
            if ui
                .add_enabled(
                    valid_scene,
                    egui::Button::new(format!("确认提交全部 {} 场", self.count)),
                )
                .clicked()
            {
                let Ok(request_id) = crate::production::nonce() else {
                    *status = "无法生成排期编号".into();
                    return None;
                };
                self.sent = Some((plan.clone(), request_id.clone()));
                return Some(Action::BookSeries { plan, request_id });
            }
        }
        op
    }
}

#[test]
fn local_recurrence_resolves_each_wall_clock_and_refuses_missing_or_ambiguous_times() {
    let first = chrono::NaiveDate::from_ymd_opt(2028, 2, 28)
        .unwrap()
        .and_hms_opt(8, 30, 0)
        .unwrap();
    let stamp = first.and_utc().timestamp();
    let times = expand(first, 3, false, |t| Some(t.and_utc().timestamp() - 3600)).unwrap();
    assert_eq!(times, [stamp + 23 * 3600, stamp + 47 * 3600]);
    let weekly = expand(first, 3, true, |t| Some(t.and_utc().timestamp() + 3600)).unwrap();
    assert_eq!(weekly, [stamp + 169 * 3600, stamp + 337 * 3600]);
    let err = expand(first, 3, false, |t| {
        (t != first + Days::new(2)).then_some(4)
    })
    .unwrap_err();
    assert!(err.contains("第 3 场"));
}

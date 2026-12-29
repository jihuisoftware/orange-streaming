//! The worker enforces disjoint target sets. Keep them visible in the desk
//! and use a separate end control for an already running window.
use super::{BTreeSet, Value, egui, json, worker};
use crate::production::automation::clock;
use chrono::{Local, TimeZone};
use orange_program::{
    end_timer::publication::{Event, Phase, valid_window},
    scene::automation::Trigger,
};

pub(super) fn reserved(s: &Value) -> BTreeSet<usize> {
    s["publication"]["schedules"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|plan| serde_json::from_value::<Event>(plan["event"].clone()).ok())
        .filter(|event| event.valid() && event.phase == Phase::Armed)
        .flat_map(|event| event.numbers.into_iter().map(usize::from))
        .collect()
}

pub(super) struct Adjustment {
    session: String,
    revision: u64,
    plan: Event,
    picker: clock::Picker,
    approved: Option<(Trigger, Value)>,
}

impl Adjustment {
    fn open(s: &Value, plan: &Event) -> Option<Self> {
        let (_, end) = plan.window()?;
        let mut picker = clock::Picker::default();
        preset(&mut picker, Some(end), 0);
        Some(Self {
            session: s["session_id"].as_str()?.to_owned(),
            revision: s["publication"]["revision"].as_u64()?,
            plan: plan.clone(),
            picker,
            approved: None,
        })
    }

    fn current(&self, s: &Value) -> bool {
        let info = &s["publication"];
        s["session_id"] == self.session
            && info["revision"] == self.revision
            && info["retime_windows"] == true
            && info["schedules"].as_array().is_some_and(|plans| {
                plans.iter().any(|item| {
                    item["remaining_ms"].as_u64().is_some_and(|ms| ms > 0)
                        && serde_json::from_value::<Event>(item["event"].clone())
                            .as_ref()
                            .ok()
                            == Some(&self.plan)
                })
            })
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, s: &Value, run: &worker::Run) -> bool {
        if !self.current(s) || run.stopping() {
            ui.weak("时段状态已变化，原修改未提交。");
            return true;
        }
        let Some((start, old)) = self.plan.window() else {
            return true;
        };
        ui.strong(format!("调整停推时间 · 目标 {}", self.plan.targets()));
        ui.label(format!("原停推 · {}", clock::label(old)));
        ui.weak("确认前仍按原时刻停推。已手动停掉的线路不会重新开推。");
        ui.horizontal_wrapped(|ui| {
            for (label, delta) in [
                ("原定前 1 分钟", -60),
                ("原定后 10 秒", 10),
                ("原定后 5 分钟", 300),
            ] {
                if ui.button(label).clicked() {
                    preset(&mut self.picker, Some(old), delta);
                }
            }
        });
        ui.push_id(("change-stop", self.plan.revision), |ui| {
            self.picker.show(ui)
        });
        if ui.button("保留原停推时间").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            return true;
        }
        let Ok(until) = self.picker.trigger() else {
            self.approved = None;
            return false;
        };
        if !valid_window(start, until) || until.target_ms() == old.target_ms() {
            self.approved = None;
            ui.weak("请选择不同的未来时刻，须晚于开推且时段总长小于 24 小时。");
            return false;
        }
        let extend = until.target_ms() > old.target_ms();
        let permit = &s["publication"]["permit"];
        let context = &permit["context"];
        if extend {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "延长后会继续公开发送直播画面和声音，关闭工作台后仍执行。",
            );
            if !context.is_object() || s["publication"]["can_schedule_start"] != true {
                self.approved = None;
                ui.weak("请等待录像、主节目和音频就绪后再申请延长。");
                return false;
            }
            if !self
                .approved
                .as_ref()
                .is_some_and(|(end, review)| *end == until && review == context)
            {
                self.approved = None;
                if ui.button("已核对延长期间的节目和目标").clicked() {
                    self.approved = Some((until, context.clone()));
                }
                return false;
            }
        } else {
            self.approved = None;
        }
        let button = if extend {
            "确认延长推流"
        } else {
            "确认提前停推"
        };
        if ui.button(button).clicked() {
            run.send(
                json!({"command":"retime_publication","expected":self.revision,
                "schedule":self.plan.revision,"previous":old,"until":until,"permit":permit}),
            );
            return true;
        }
        false
    }
}

pub(super) fn status(
    ui: &mut egui::Ui,
    s: &Value,
    run: &worker::Run,
    edit: &mut Option<Adjustment>,
) -> bool {
    let Some(plans) = s["publication"]["schedules"]
        .as_array()
        .filter(|plans| !plans.is_empty())
    else {
        return false;
    };
    let mut draw = |ui: &mut egui::Ui| {
        for plan in plans {
            let Ok(event) = serde_json::from_value::<Event>(plan["event"].clone()) else {
                continue;
            };
            if !event.valid() || event.phase != Phase::Armed {
                continue;
            }
            let targets = event.targets();
            ui.push_id(("scheduled-route",event.revision),|ui|{
                let left=plan["remaining_ms"].as_u64().unwrap_or_default().div_ceil(1000);
                ui.strong(format!("{} · 目标 {targets} · 剩余 {left} 秒",event.action.label()));
                ui.label(clock::label(event.at));
                if let Some((_,end))=event.window() && !event.window_stop(){
                    ui.label(format!("停推 · {}",clock::label(end)));
                }
                if s["publication"]["retime_windows"] == true && event.window().is_some()
                    && ui.add_enabled(!run.stopping() && left > 0, egui::Button::new(format!("修改停推时间 {targets}…"))).clicked()
                {
                    *edit=Adjustment::open(s,&event);
                }
                let button=if event.window_stop(){format!("立即结束时段 {targets}")}
                    else if plans.len()==1{"取消定时推流操作".into()}
                    else{format!("取消安排 {targets}")};
                if ui.add_enabled(!run.stopping(),egui::Button::new(button)).clicked(){
                    *edit=None;
                    run.send(json!({"command":"cancel_publication","expected":s["publication"]["revision"],
                        "schedule":event.revision,"stop_now":event.window_stop()}));
                }
                ui.separator();
            });
        }
    };
    if plans.len() > 2 {
        egui::ScrollArea::vertical()
            .id_salt("route-schedules")
            .max_height(210.)
            .show(ui, draw);
    } else {
        draw(ui);
    }
    ui.weak("后台也会执行。手动停推会取消尚未开推的安排。立即结束时段只停掉该组目标。");
    if let Ok(e) = serde_json::from_value::<Event>(s["publication"]["last"].clone())
        && e.valid()
        && matches!(
            e.phase,
            Phase::Changed | Phase::ClockChanged | Phase::Missed | Phase::SafeStop
        )
    {
        ui.colored_label(ui.visuals().warn_fg_color, e.description());
    }
    true
}

fn preset(picker: &mut clock::Picker, start: Option<Trigger>, seconds: i64) {
    if let Some(ms) = start.and_then(Trigger::target_ms)
        && let Ok(ms) = i64::try_from(ms)
        && let Some(end) = ms.checked_add(seconds * 1000)
        && let Some(time) = Local.timestamp_millis_opt(end).single()
    {
        picker.set(time.naive_local());
    }
}

pub(super) fn choose_end(
    ui: &mut egui::Ui,
    start: Option<Trigger>,
    end: &mut Option<clock::Picker>,
) -> bool {
    let mut paired = end.is_some();
    if ui.checkbox(&mut paired, "同时安排停推").changed() {
        *end = paired.then(|| {
            let mut picker = clock::Picker::default();
            preset(&mut picker, start, 1800);
            picker
        });
    }
    let Some(picker) = end else {
        return true;
    };
    ui.strong("停推时刻");
    ui.horizontal_wrapped(|ui| {
        for (label, seconds) in [
            ("开推后 10 秒", 10),
            ("开推后 30 分钟", 1800),
            ("开推后 1 小时", 3600),
        ] {
            if ui
                .add_enabled(start.is_some(), egui::Button::new(label))
                .clicked()
            {
                preset(picker, start, seconds);
            }
        }
    });
    ui.push_id("window-end", |ui| picker.show(ui));
    if let (Some(begin), Ok(until)) = (start, picker.trigger())
        && valid_window(begin, until)
    {
        ui.weak("停推时刻已固定，连接或重试耗时不会延长时段。开推后可提前结束，不能撤销停推保护。");
        true
    } else {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "停推时刻须晚于开推时刻，且两者都在未来 24 小时内。",
        );
        false
    }
}

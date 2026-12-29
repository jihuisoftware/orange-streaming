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

pub(super) fn status(ui: &mut egui::Ui, s: &Value, run: &worker::Run) -> bool {
    let Some(plans) = s["publication"]["schedules"]
        .as_array()
        .filter(|plans| !plans.is_empty())
    else {
        return false;
    };
    let draw = |ui: &mut egui::Ui| {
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
                let button=if event.window_stop(){format!("立即结束时段 {targets}")}
                    else if plans.len()==1{"取消定时推流操作".into()}
                    else{format!("取消安排 {targets}")};
                if ui.add_enabled(!run.stopping(),egui::Button::new(button)).clicked(){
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

//! Timed actions always use a separate worker command. An old worker must
//! never interpret a scheduled enable as an immediate selection.
use super::{BTreeSet, Review, Value, egui, json, worker};
use crate::production::automation::clock;
use orange_program::end_timer::publication::{Action, Event, Phase};

fn event(snapshot: &Value) -> Option<Event> {
    serde_json::from_value::<Event>(snapshot["publication"]["schedule"]["event"].clone())
        .ok()
        .filter(Event::valid)
}

pub(in crate::production) fn summary(s: &Value) -> Option<String> {
    let e = event(s)?;
    if e.phase != Phase::Armed {
        return None;
    }
    let left = s["publication"]["schedule"]["remaining_ms"]
        .as_u64()?
        .div_ceil(1000);
    let count = s["publication"]["schedules"].as_array().map_or(0, Vec::len);
    let prefix = if count > 1 {
        format!("{count} 项安排 · 下一项")
    } else {
        String::new()
    };
    Some(format!(
        "{prefix}{} {} · 剩余 {left} 秒",
        e.action.label(),
        e.targets()
    ))
}

pub(super) fn status(
    ui: &mut egui::Ui,
    s: &Value,
    run: &worker::Run,
    edit: &mut Option<super::windows::Adjustment>,
) -> bool {
    if super::windows::status(ui, s, run, edit) {
        return true;
    }
    let Some(event) = event(s) else {
        return false;
    };
    if event.phase != Phase::Armed {
        let text = format!("上次安排 · {}", event.description());
        if matches!(
            event.phase,
            Phase::Changed | Phase::Missed | Phase::ClockChanged | Phase::SafeStop
        ) {
            ui.colored_label(ui.visuals().warn_fg_color, text);
        } else {
            ui.weak(text);
        }
        return false;
    }
    ui.colored_label(ui.visuals().warn_fg_color, summary(s).unwrap_or_default());
    ui.label(clock::label(event.at));
    if event.action == Action::Enable {
        ui.weak("保持录像和已核对的节目状态。关闭工作台转入后台后仍会尝试开推。");
    } else {
        ui.weak("停推不结束本场。手动停掉其他线路不会取消本次停推。");
    }
    if ui
        .add_enabled(!run.stopping(), egui::Button::new("取消定时推流操作"))
        .clicked()
    {
        run.send(json!({"command":"cancel_publication","expected":s["publication"]["revision"]}));
    }
    true
}

impl Review {
    pub(super) fn timed(
        &mut self,
        ui: &mut egui::Ui,
        active: &BTreeSet<String>,
        s: &Value,
        run: &worker::Run,
    ) -> Option<bool> {
        let pending = s["publication"]["schedule"]["event"]["phase"] == "armed";
        let windows = s["publication"]["route_windows"] == true;
        if s["publication"]["schedule_version"] != 1 || pending && (self.stop_all || !windows) {
            return None;
        }
        if !pending {
            let mut enabled = self.clock.is_some();
            if ui.checkbox(&mut enabled, "按指定时刻执行").changed() {
                self.clock = enabled.then(Default::default);
                self.end = None;
            }
        }
        let picker = self.clock.as_mut()?;
        let start = !self.targets.is_subset(active);
        let stop = !active.is_subset(&self.targets);
        if start != stop {
            let numbers = super::watch::routes(s)
                .into_iter()
                .filter(|route| active.contains(route.id) != self.targets.contains(route.id))
                .map(|route| format!("#{}", route.number))
                .collect::<Vec<_>>()
                .join("、");
            let action = if start { Action::Enable } else { Action::Stop };
            ui.strong(format!("{} · 目标 {numbers}", action.label()));
        }
        let valid = match (start, stop) {
            (true, true) => {
                ui.weak("定时开推和停推请分开安排。");
                false
            }
            (false, false) => {
                ui.weak("请选择要变更的推流目标。");
                false
            }
            (true, false) => {
                ui.colored_label(ui.visuals().warn_fg_color,"到时将公开发送当时的实时画面和声音。后台仍执行。节目或录像状态变化、错过时刻或时钟异常将取消开推。");
                let ok = s["publication"]["can_schedule_start"] == true;
                if !ok {
                    ui.weak("请先确认录像正在写入、已退出备用且节目来源正常。");
                }
                ok
            }
            (false, true) => {
                ui.weak("到时只停止上方列出的目标，本场继续。若错过时刻或系统时间大幅变化，将立即停掉这些线路。");
                true
            }
        };
        picker.show(ui);
        let at = picker.trigger().ok();
        let end_valid = if start && !stop && windows {
            super::windows::choose_end(ui, at, &mut self.end)
        } else {
            self.end = None;
            true
        };
        let label = if self.end.is_some() {
            "确认推流时段"
        } else if start {
            "确认定时开推"
        } else {
            "确认定时停推"
        };
        Some(
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        valid && end_valid && at.is_some() && !run.stopping(),
                        egui::Button::new(label),
                    )
                    .clicked()
                {
                    let mut command=json!({"command":"schedule_publication","expected":self.revision,"at":at,
                        "targets":self.targets,"permit":s["publication"]["permit"]});
                    if let Some(end)=&self.end{
                        let Ok(until)=end.trigger() else{return false;};
                        command["until"]=json!(until);
                    }
                    run.send(command);
                    true
                } else {
                    ui.button("取消线路操作").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                }
            })
            .inner,
        )
    }
}

#[test]
fn toolbar_uses_only_valid_pending_target_numbers() {
    let mut s = json!({"publication":{"schedule":{"remaining_ms":2501,"event":{"revision":1,"at":{"kind":"at_time","unix_seconds":1800000000,"offset_minutes":480},"action":"stop","phase":"armed","numbers":[1,3]}}}});
    assert_eq!(summary(&s).as_deref(), Some("定时停推 #1、#3 · 剩余 3 秒"));
    s["publication"]["schedule"]["event"]["phase"] = "cancelled".into();
    assert!(summary(&s).is_none());
    s["publication"]["schedule"]["event"]["phase"] = "armed".into();
    s["publication"]["schedule"]["event"]["numbers"] = json!([0]);
    assert!(summary(&s).is_none());
}

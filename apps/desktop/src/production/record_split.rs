//! The operator chooses a file boundary, never a publisher restart.
//! A rolling recording needs separate consent for its shorter retention window.
use eframe::egui;
use orange_program::recording::split::{Phase, Request, Status};
use serde_json::Value;

pub(crate) fn show(
    ui: &mut egui::Ui,
    session: Option<&str>,
    rec: &Value,
    enabled: bool,
) -> Option<Request> {
    let session = session?;
    let status: Status = serde_json::from_value(rec.get("split")?.clone()).ok()?;
    let recovery = &rec["relocation"]["recovery"];
    if let Ok(cause) =
        serde_json::from_value::<orange_program::recording::Fault>(recovery["cause"].clone())
    {
        let message = if let Some(part) = recovery["resumed_part"].as_u64() {
            format!("录像曾中断，第 {part} 段起使用过备用目录。请检查原盘末段。")
        } else if rec["state"] == "failed" {
            "未能在备用目录恢复录像，请核对磁盘并手动重新录制。".into()
        } else {
            "录像中断，等待新关键帧和音频，在备用目录续录。".into()
        };
        ui.colored_label(ui.visuals().warn_fg_color, message)
            .on_hover_text(cause.label());
        if let Ok(report) = serde_json::from_value::<orange_program::recording::split::RecoveryReport>(
            recovery.clone(),
        ) {
            if report.valid() {
                ui.weak(report.description()).on_hover_text(
                    "用时从发现故障算起。视频包间隔包括正常帧间距，不能代表实际缺失时长。",
                );
            } else {
                let step = if report.keyframe_ms.is_some() {
                    "等待匹配音频"
                } else if report.requested_idr {
                    "已请求关键帧"
                } else {
                    "等待关键帧"
                };
                ui.label(format!(
                    "{step} · 已等待 {} ms · 跳过 {} 个视频包",
                    report.elapsed_ms, report.discarded_video
                ));
            }
        }
    }
    if rec["state"] != "recording" {
        return None;
    }
    let run = rec["run"].as_u64()?;
    let part = u32::try_from(rec["parts"].as_u64()?).ok()?;
    if part == 0 || run == 0 {
        return None;
    }
    let keep_recent: Option<u16> = serde_json::from_value(rec["keep_recent"].clone()).ok()?;
    let edit = Request {
        run,
        part,
        revision: status.revision,
        cancel: status.phase == Phase::Waiting,
        keep_recent,
    };
    let moving = rec["relocation"]["requested"] == true;
    ui.push_id(("split", session, run, part, status.revision), |ui| {
        ui.horizontal_wrapped(|ui| {
            match status.phase {
                Phase::Waiting => {
                    let plan = &rec["relocation"]["plan"];
                    if plan.is_object() && plan["due"] != true {
                        if plan["trigger"]["kind"]=="storage_fault"{
                            ui.label("已启用备用目录 · 写盘故障时尝试一次");
                        } else if let Some(ms)=plan["remaining_ms"].as_u64(){
                            ui.label(format!("自动换目录 · 还需录制 {} 秒",ms.div_ceil(1000)));
                        }else if let Some(bytes)=plan["threshold_bytes"].as_u64(){
                            ui.label(format!("自动换目录 · 原盘剩余 {} MiB 时触发",bytes/orange_program::recording::MIB));
                            if rec["free_bytes"].is_null() {ui.weak("原盘可用空间未知，暂不触发。");}
                        }
                    }else if moving {
                        ui.label("等待关键帧换目录，当前文件仍在写入");
                    }else{
                        ui.label("等待下一个关键帧分段，当前文件仍在写入");
                    }
                    let label=if plan["trigger"]["kind"]=="storage_fault" {"取消备用目录"}else if plan.is_object() {"取消自动换目录"} else {"取消分段"};
                    return ui
                        .add_enabled(enabled, egui::Button::new(label))
                        .clicked()
                        .then_some(edit);
                }
                Phase::Queued | Phase::Sealing => {
                    ui.spinner();
                    ui.label(if moving {"正在更换目录并保存上一段"}else{"正在切换录像文件并保存上一段"});
                    return None;
                }
                Phase::Complete if status.from_part.checked_add(1) == Some(part) && recovery["resumed_part"]!=part => {
                    if moving {ui.strong("已换目录续录");}
                    ui.weak(format!("已保存第 {} 段", status.from_part));
                }
                Phase::Superseded => {
                    ui.weak(if moving {"已自动分段，未更换目录，请重新选择。"}else{"录像已自动分段"});
                }
                Phase::Refused => {
                    let reason=serde_json::from_value::<orange_program::recording::Fault>(rec["relocation"]["fault"].clone())
                        .map(|fault|fault.label()).unwrap_or("请核对新目录的空间和权限");
                    ui.colored_label(ui.visuals().warn_fg_color,format!("仍在原目录录制。新目录切换失败 · {reason}"));
                }
                Phase::Cancelled if status.from_part == part => {
                    ui.weak("已取消分段");
                }
                _ => {}
            }
            let id = ui.make_persistent_id("rolling-split");
            let ready = enabled && status.ready;
            let confirmed = ui.data(|data| data.get_temp::<Request>(id)) == Some(edit);
            if let Some(limit) = keep_recent
                && confirmed
            {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("除额外保留的文件外，只保留最近 {limit} 个完整分段。现在分段可能提前永久删除较早的录像。"),
                );
                let send = ui
                    .add_enabled(ready, egui::Button::new("确认滚动分段"))
                    .clicked();
                if send || ui.button("返回").clicked() {
                    ui.data_mut(|d| d.remove::<Request>(id));
                }
                return send.then_some(edit);
            }
            if ui
                .add_enabled(ready, egui::Button::new("新建录像分段"))
                .on_hover_text(
                    "下一关键帧开始新文件，保持当前录制和推流。外部输入的等待时间取决于上游。",
                )
                .clicked()
            {
                if keep_recent.is_some() {
                    ui.data_mut(|d| d.insert_temp(id, edit));
                } else {
                    return Some(edit);
                }
            }
            None
        })
        .inner
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn rolling_split_requires_a_fresh_confirmation_for_each_run_and_part() {
        let ctx = egui::Context::default();
        let mut rec = json!({"state":"recording","parts":2,"run":1,"keep_recent":2,
            "split":{"phase":"idle","from_part":0,"revision":0,"ready":true}});
        let click = |r: &Value, session: &str, label: &str, enabled: bool| {
            let mut choice = None;
            let mut draw = |events| {
                ctx.run(
                    egui::RawInput {
                        events,
                        focused: true,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            if let Some(action) = show(ui, Some(session), r, enabled) {
                                choice = Some(action);
                            }
                        });
                    },
                )
            };
            draw(vec![]);
            let frame = draw(vec![]);
            let pos = frame
                .shapes
                .iter()
                .find_map(|v| match &v.shape {
                    egui::Shape::Text(t) if t.galley.job.text == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            let press = |pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            };
            draw(vec![egui::Event::PointerMoved(pos), press(true)]);
            draw(vec![press(false)]);
            choice
        };
        assert!(click(&rec, "first", "新建录像分段", true).is_none());
        assert!(click(&rec, "second", "新建录像分段", true).is_none());
        rec["run"] = 2.into();
        assert!(click(&rec, "second", "新建录像分段", true).is_none());
        rec["parts"] = 3.into();
        assert!(click(&rec, "second", "新建录像分段", true).is_none());
        assert!(click(&rec, "second", "确认滚动分段", false).is_none());
        let requested = click(&rec, "second", "确认滚动分段", true).unwrap();
        assert_eq!(
            requested,
            Request {
                run: 2,
                part: 3,
                revision: 0,
                cancel: false,
                keep_recent: Some(2)
            }
        );
        rec["split"] = json!({"phase":"waiting","from_part":3,"revision":1,"ready":false});
        assert_eq!(
            click(&rec, "second", "取消分段", true),
            Some(Request {
                revision: 1,
                cancel: true,
                ..requested
            })
        );
        rec["run"] = 3.into();
        rec["keep_recent"] = Value::Null;
        rec["split"] = json!({"phase":"idle","from_part":0,"revision":0,"ready":true});
        assert!(
            click(&rec, "second", "新建录像分段", true)
                .unwrap()
                .keep_recent
                .is_none()
        );
    }
}

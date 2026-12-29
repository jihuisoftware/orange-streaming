//! Monthly room totals come from the server's full scoped month. The
//! currently visible page of individual shows may contain none of them.
use super::{Workspace, egui, money};
use orange_program::usage::{RoomOrder, RoomPage, RoomQuery, RoomUsage};

pub(super) enum Choice {
    Compare(RoomQuery),
    Scope(Option<i64>),
}

fn row(ui: &mut egui::Ui, workspace: &Workspace, r: &RoomUsage) -> bool {
    let title = workspace
        .rooms
        .iter()
        .find(|s| s.id == r.room)
        .map_or("未载入房间名称", |s| s.title.as_str());
    let t = &r.totals;
    let mut inspect = false;
    ui.push_id(r.room, |ui| {
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("#{} · {title}", r.room));
                ui.label(format!("{} 场", r.shows));
                if r.live > 0 {
                    ui.label(format!("{} 场计量中", r.live));
                }
                inspect = ui.button(format!("查看 #{} 场次", r.room)).clicked();
            });
            if r.shows > 0 && r.unmetered == r.shows {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "待核对 · 全部场次均为历史未计量，费用和用量不可用。",
                );
                return;
            }
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!(
                    "含预留 ¥{}",
                    money(r.cost_fen.saturating_add(r.reserved_fen))
                ));
                ui.label(format!(
                    "已记录 ¥{} · 预留 ¥{}",
                    money(r.cost_fen),
                    money(r.reserved_fen)
                ));
            });
            ui.label(format!(
                "节目 {:.2} 分钟 · 目的地 {:.2} 分钟 · 模型 {} 次 · 重试 {} 次",
                t.programme_ms as f64 / 60000.,
                t.output_ms as f64 / 60000.,
                t.model_calls,
                t.retries
            ));
            let gpu = t.gpu_engine_ms.map_or_else(
                || "GPU 读数不可用".to_owned(),
                |ms| {
                    format!(
                        "GPU 引擎 {:.3} 秒 · 采样覆盖 {:.2} 秒",
                        ms as f64 / 1000.,
                        t.gpu_sample_ms as f64 / 1000.
                    )
                },
            );
            ui.weak(format!(
                "发送 {:.2} MiB · {gpu}",
                t.media_bytes as f64 / 1_048_576.
            ));
            if r.partial > 0 || r.unmetered > 0 || t.rejected > 0 {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!(
                        "待核对 · 观测不完整 {} 场 · 历史未计量 {} 场 · 拒绝读数 {} 条",
                        r.partial, r.unmetered, t.rejected
                    ),
                );
            }
        });
    });
    inspect
}

pub(super) fn show(
    ui: &mut egui::Ui,
    workspace: &Workspace,
    room: Option<i64>,
    page: &RoomPage,
) -> Option<Choice> {
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(format!(
            "当前范围 · {} 间房 · {} 场 · 预留 ¥{} · {} 间待核对",
            page.count,
            page.shows,
            money(page.reserved_fen),
            page.flagged
        ));
        if room.is_some() && ui.button("返回全部房间").clicked() {
            action = Some(Choice::Scope(None));
        }
    });
    if room.is_some() || page.count == 0 {
        return action;
    }
    ui.collapsing("按房间对比",|ui|{
        ui.weak("按 UTC 开播月汇总全部场次。排序和筛选只影响房间列表，不改变总计、下方场次或 CSV 范围。");
        let mut query=page.query;
        ui.horizontal_wrapped(|ui|{
            ui.label("降序");
            ui.selectable_value(&mut query.order,RoomOrder::Committed,"含预留费用");
            ui.selectable_value(&mut query.order,RoomOrder::Programme,"节目时长");
            ui.selectable_value(&mut query.order,RoomOrder::Retries,"重试次数");
            ui.checkbox(&mut query.review_only,"只看待核对");
        });
        if query!=page.query{
            query.page=0;
            action=Some(Choice::Compare(query));
        }
        ui.horizontal_wrapped(|ui|{
            if ui.add_enabled(page.query.page>0,egui::Button::new("上一组房间")).clicked(){
                action=Some(Choice::Compare(RoomQuery{page:page.query.page.saturating_sub(1),..page.query}));
            }
            if page.items.is_empty() {
                ui.label(if page.matching()==0 {"无待核对房间"}else{"本组已无房间，请刷新。"});
            }else{
                ui.label(format!("第 {}–{} 间，共 {} 间",page.query.offset()+1,
                    page.query.offset()+page.items.len() as i64,page.matching()));
            }
            if ui.add_enabled(page.more(),egui::Button::new("下一组房间")).clicked(){
                action=Some(Choice::Compare(RoomQuery{page:page.query.page.saturating_add(1),..page.query}));
            }
        });
        egui::ScrollArea::vertical().id_salt(("usage-rooms",workspace.id,page.query.page,
            page.query.review_only,page.query.order as u8)).max_height(445.).show(ui,|ui|{
            for r in &page.items{
                if row(ui,workspace,r){action=Some(Choice::Scope(Some(r.room)));}
            }
        });
        ui.weak("费用按场次取整后合计。缺少读数的时段可能没有计入。直播中的数值和排序会随刷新变化。");
    });
    action
}

#[cfg(test)]
mod tests {
    use super::super::Panel;
    use super::*;
    use orange_program::{team::Action, usage::Report};
    use serde_json::{Value, json};

    fn report() -> Value {
        json!({"month":"2097-03","policy":{},"room":null,"revision":1,
          "spent_fen":600,"scope_fen":600,"committed_fen":850,"unknown":1,"lines":[],"more":false,
          "totals":{"programme_ms":5000,"output_ms":10000,"model_calls":2,"retries":4,
            "media_bytes":999,"gpu_engine_ms":0,"gpu_sample_ms":1000},
          "by_room":{"query":{},"count":21,"flagged":1,"shows":150,"reserved_fen":250,
            "items":[{"room":23,"shows":14,"partial":1,"unmetered":0,"live":1,
              "cost_fen":105,"reserved_fen":220,"rejected":2,"programme_ms":5000,
              "output_ms":10000,"model_calls":2,"media_bytes":999,"retries":4,
              "gpu_engine_ms":null,"gpu_sample_ms":0}]}})
    }

    #[test]
    fn original_clients_and_reports_do_not_require_comparison_fields() {
        let old = json!({"operation":"usage","month":"2097-03","room":23,"after":0});
        let action: Action = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(serde_json::to_value(action).unwrap(), old);
        let mut old_report = report();
        old_report.as_object_mut().unwrap().remove("by_room");
        assert!(
            serde_json::from_value::<Report>(old_report)
                .unwrap()
                .by_room
                .is_none()
        );
        for invalid in [
            json!({"page":-1}),
            json!({"order":"private"}),
            json!({"team":1}),
        ] {
            let mut request = old.clone();
            request["comparison"] = invalid;
            assert!(serde_json::from_value::<Action>(request).is_err());
        }
    }

    #[test]
    fn an_entirely_unmetered_room_has_no_numeric_cost_or_usage_label() {
        let mut r = report();
        r["by_room"]["items"][0]["unmetered"] = 14.into();
        let page: RoomPage = serde_json::from_value(r["by_room"].clone()).unwrap();
        let workspace: Workspace = serde_json::from_value(json!({"id":1,"name":"fixture",
            "member":{"id":3,"name":"reader","active":true,"role":"viewer"},"rooms":[]}))
        .unwrap();
        let ctx = egui::Context::default();
        let frame = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                row(ui, &workspace, &page.items[0]);
            });
        });
        let mut shown = String::new();
        for item in frame.shapes {
            if let egui::Shape::Text(t) = item.shape {
                shown.push_str(&t.galley.job.text);
            }
        }
        assert!(shown.contains("历史未计量") && shown.contains("查看 #23 场次"));
        assert!(!shown.contains('¥') && !shown.contains("分钟") && !shown.contains("MiB"));
    }

    #[test]
    fn paging_and_filtering_keep_the_show_cursor_until_drilling_into_a_room() {
        let workspace: Workspace = serde_json::from_value(json!({"id":1,"name":"fixture",
            "member":{"id":3,"name":"reader","active":true,"role":"viewer"},
            "rooms":[{"id":23,"title":"Studio","revision":1}]}))
        .unwrap();
        let mut panel = Panel {
            month: "2097-03".into(),
            after: vec![0, 105],
            ..Default::default()
        };
        panel.apply(serde_json::from_value(report()).unwrap());
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let click = |p: &mut Panel, label: &str| {
            let mut result = None;
            let mut draw = |events| {
                ctx.run(
                    egui::RawInput {
                        events,
                        focused: true,
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(940., 1000.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            if let Some(cmd) = p.show(ui, &workspace, "", "") {
                                result = Some(serde_json::to_value(cmd).unwrap());
                            }
                        });
                    },
                )
            };
            draw(vec![]);
            let labels = draw(vec![])
                .shapes
                .into_iter()
                .filter_map(|v| {
                    if let egui::Shape::Text(t) = v.shape {
                        let r = t.visual_bounding_rect().intersect(v.clip_rect);
                        if r.is_positive() {
                            return Some((t.galley.job.text.clone(), r.center()));
                        }
                    }
                    None
                })
                .collect::<Vec<_>>();
            let pos = labels
                .iter()
                .find(|(s, _)| s == label)
                .unwrap_or_else(|| panic!("missing {label}"))
                .1;
            let press = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            draw(vec![egui::Event::PointerMoved(pos), press(true)]);
            draw(vec![press(false)]);
            (result, labels)
        };
        assert!(click(&mut panel, "按房间对比").0.is_none());
        let (next, labels) = click(&mut panel, "下一组房间");
        let next = next.unwrap();
        assert_eq!(next["after"], 105);
        assert_eq!(next["comparison"]["page"], 1);
        for value in [
            "#23 · Studio",
            "GPU 读数不可用",
            "含预留 ¥3.25",
            "拒绝读数 2 条",
        ] {
            assert!(
                labels.iter().any(|(s, _)| s.contains(value)),
                "missing {value}"
            );
        }
        let mut changed = report();
        changed["by_room"]["query"] = next["comparison"].clone();
        panel.apply(serde_json::from_value(changed).unwrap());
        let retry = click(&mut panel, "重试次数").0.unwrap();
        assert_eq!(retry["comparison"]["page"], 0);
        assert_eq!(retry["comparison"]["order"], "retries");
        let issues = click(&mut panel, "只看待核对").0.unwrap();
        assert_eq!(issues["comparison"]["review_only"], true);
        assert_eq!(issues["after"], 105);
        panel.details = Some((27, vec![]));
        let selected = click(&mut panel, "查看 #23 场次").0.unwrap();
        assert_eq!(
            selected,
            json!({"operation":"usage","month":"2097-03","room":23,"after":0})
        );
        assert!(panel.details.is_none());
        assert_eq!(panel.after, [0]);
        let mut data = report();
        data["room"] = 23.into();
        panel.apply(serde_json::from_value(data).unwrap());
        let back = click(&mut panel, "返回全部房间").0.unwrap();
        assert_eq!(
            back,
            json!({"operation":"usage","month":"2097-03","room":null,"after":0})
        );
    }
}

use super::calendar::local_time;
use eframe::egui;
use orange_program::team::{Action, NodeRoute, Role};

pub(super) fn show(
    ui: &mut egui::Ui,
    nodes: &[NodeRoute],
    room: i64,
    role: Role,
) -> Option<Action> {
    let mut action = None;
    if nodes.is_empty() {
        ui.label("此房间还没有已注册节点。");
    }
    for node in nodes {
        ui.group(|ui| {
            ui.strong(format!("{} · 线路 #{}", node.name, node.route));
            let state = if node.workers.is_empty() {
                "离线"
            } else if node.draining {
                "排空中"
            } else if node.slot_available == Some(false) {
                "整机名额已满"
            } else {
                "接收任务"
            };
            ui.label(format!("{state} · 最近心跳 {}", local_time(node.last_seen)));
            if let Some(id) = node.active_show {
                ui.label(format!("本线路持有场次 #{id}"));
            }
            for worker in &node.workers {
                ui.label(format!("在线进程 {worker}"));
            }
            let slots = node.slots.map_or_else(
                || "沿用团队并发及线路限制".into(),
                |v| format!("整机最多 {v} 场"),
            );
            ui.label(format!(
                "{} · {} · {slots}",
                node.hardware.arch,
                node.hardware.cpu_threads.map_or_else(
                    || "CPU 线程数未知".into(),
                    |v| format!("{v} 个可用 CPU 线程")
                )
            ));
            match &node.hardware.adapters {
                None => {
                    ui.label("无法读取显卡信息");
                }
                Some(gpus) if gpus.is_empty() => {
                    ui.label("未枚举到硬件显卡");
                }
                Some(gpus) => {
                    for gpu in gpus {
                        ui.label(format!(
                            "{} · 专用显存 {} MiB · 共享内存 {} MiB",
                            gpu.name, gpu.dedicated_mib, gpu.shared_mib
                        ));
                    }
                }
            }
            match &node.hardware.voices {
                Some(list) if !list.is_empty() => {
                    ui.label(format!(
                        "本线路中文音色：{}",
                        list.iter()
                            .map(|v| v.name.as_str())
                            .collect::<Vec<_>>()
                            .join("、")
                    ));
                }
                Some(_) => {
                    ui.label("本线路未发现简体中文音色");
                }
                None => {
                    ui.label("本线路暂无在线音色清单");
                }
            }
            if role == Role::Admin
                && ui
                    .button("检查维护影响")
                    .on_hover_text("查看本团队在此节点的在播场次、迁移和未来 24 小时的相关排期。不会更改接单状态。")
                    .clicked()
            {
                action = Some(Action::NodeImpact {
                    room,
                    node: node.node,
                    revision: node.revision,
                });
            }
            if role == Role::Admin
                && ui
                    .button(if node.draining {
                        "恢复本团队在此节点接单"
                    } else {
                        "排空本团队在此节点的新任务"
                    })
                    .clicked()
            {
                action = Some(Action::SetNodeDrain {
                    room,
                    node: node.node,
                    revision: node.revision,
                    drain: !node.draining,
                });
            }
        });
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::team::Reply;

    #[test]
    #[ignore = "run with a temporary PostgreSQL team, live nodes and an admin seat"]
    fn native_admin_drains_registered_spare() {
        let base =
            super::super::endpoint(&std::env::var("ORANGE_TEST_TEAM_BASE").unwrap()).unwrap();
        let key = std::env::var("ORANGE_TEST_TEAM_MEMBER").unwrap();
        let room = std::env::var("ORANGE_TEST_NODE_ROOM")
            .unwrap()
            .parse()
            .unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let api = |op| {
            rt.block_on(super::super::call(base.clone(), key.clone(), op))
                .unwrap()
        };
        let Reply::Calendar(cal) = api(Action::Calendar { room }) else {
            panic!("missing node inventory")
        };
        let spare = cal.nodes.iter().find(|n| n.name == "spare-1").unwrap();
        assert!(!spare.draining && !spare.workers.is_empty());
        let ctx = egui::Context::default();
        let mut action = None;
        let mut draw = |role, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 1600.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if let Some(choice) = show(ui, &cal.nodes, room, role) {
                            action = Some(choice);
                        }
                    });
                },
            )
        };
        const LABEL: &str = "排空本团队在此节点的新任务";
        let points = |frame: &egui::FullOutput, label: &str| -> Vec<egui::Pos2> {
            frame
                .shapes
                .iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape
                        && t.galley.job.text == label
                    {
                        let rect = t.visual_bounding_rect().intersect(s.clip_rect);
                        return rect.is_positive().then(|| rect.center());
                    }
                    None
                })
                .collect()
        };
        for role in [Role::Viewer, Role::Operator] {
            assert!(points(&draw(role, vec![]), LABEL).is_empty());
        }
        let frame = draw(Role::Admin, vec![]);
        let header = points(&frame, &format!("{} · 线路 #{}", spare.name, spare.route))[0];
        let point = points(&frame, LABEL)
            .into_iter()
            .find(|p| p.y > header.y)
            .unwrap();
        let click = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let _ = draw(
            Role::Admin,
            vec![egui::Event::PointerMoved(point), click(true)],
        );
        let _ = draw(Role::Admin, vec![click(false)]);
        let receipt = api(action.expect("visible admin drain button"));
        let Reply::Calendar(after) = receipt else {
            panic!("missing drain confirmation")
        };
        assert!(
            after
                .nodes
                .iter()
                .find(|n| n.node == spare.node)
                .unwrap()
                .draining
        );
    }
}

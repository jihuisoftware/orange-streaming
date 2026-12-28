//! Retry controls follow a specific publisher wait, even across repaints.
use eframe::egui;
use orange_program::{
    team::{Console, LiveCue},
    viewing::Delivery,
};
use std::time::{Duration, Instant};

fn available(c: &Console, target: &Delivery, age: Duration) -> Option<u64> {
    let offer = target.retry.as_ref()?;
    if target.state != "retrying"
        || !offer
            .wait
            .valid_for(c.show, c.generation, &target.destination)
    {
        return None;
    }
    offer.remaining(age.as_millis().try_into().ok()?)
}

pub(super) fn poll(c: &Console) -> Option<Duration> {
    let latest = c.requests.iter().find(|r| r.kind == "retry_output");
    (c.delivery.iter().any(|t| t.state == "retrying")
        || latest.is_some_and(|r| matches!(r.state.as_str(), "queued" | "claimed"))
        || latest.is_some()
            && c.delivery
                .iter()
                .any(|t| matches!(t.state.as_str(), "connecting" | "waiting_keyframe")))
    .then_some(Duration::from_millis(450))
}

pub(super) fn show(ui: &mut egui::Ui, c: &Console, refreshed: Option<Instant>) -> Option<LiveCue> {
    let age = refreshed.map(|v| v.elapsed()).unwrap_or(Duration::MAX);
    if let Some(last) = c.requests.iter().find(|v| v.kind == "retry_output") {
        let state = match last.state.as_str() {
            "queued" | "claimed" => "等待节点处理",
            "accepted" => "节点已跳过本轮等待，请核对目标连接和观看端",
            "expired" | "rejected" => "等待已变化，未执行本次重试",
            "revoked" => "操作权限已变化",
            "cancelled" => "重试已取消",
            _ => "未收到节点确认，请核对当前线路状态",
        };
        ui.weak(format!("最近单路重试 #{} · {state}", last.id));
    }
    for target in c.delivery.iter().filter(|t| t.state == "retrying") {
        let Some((offer, ms)) = target.retry.as_ref().zip(available(c, target, age)) else {
            ui.weak(format!("{} · 等待节点自动重连", target.destination));
            continue;
        };
        let w = &offer.wait;
        let clicked = ui
            .push_id(
                (
                    "team-output-retry",
                    w.show,
                    w.generation,
                    &w.destination,
                    w.ticket,
                ),
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "{} · 约 {:.1} 秒后自动重试",
                            w.destination,
                            ms as f32 / 1000.
                        ));
                        ui.button("立即重试")
                            .on_hover_text("只跳过这个目标的本轮等待。不会切换场景或确认告警。")
                            .clicked()
                    })
                    .inner
                },
            )
            .inner;
        if clicked {
            return Some(LiveCue::RetryOutput { wait: w.clone() });
        }
        ui.ctx()
            .request_repaint_after(Duration::from_millis(ms.min(100)));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn the_desk_drops_expired_and_misdirected_tickets() {
        let mut c:Console=serde_json::from_value(json!({"show":7,"generation":2,"remaining_calls":0,"turn":0,"state":"idle","requests":[],
        "delivery":[{"destination":"wide","connection":0,"state":"retrying","transport":"rtmp","platform":"custom",
            "retry":{"wait":{"show":7,"generation":2,"destination":"wide","ticket":54},"remaining_ms":800}}]})).unwrap();
        let can_click = |c: &Console, ms| available(c, &c.delivery[0], Duration::from_millis(ms));
        assert_eq!(poll(&c), Some(Duration::from_millis(450)));
        assert_eq!(can_click(&c, 799), Some(1));
        assert_eq!(can_click(&c, 800), None);
        c.generation = 3;
        assert_eq!(can_click(&c, 1), None);
        c.generation = 2;
        c.delivery[0].destination = "tall".into();
        assert_eq!(can_click(&c, 1), None);
        c.delivery[0].destination = "wide".into();
        c.delivery[0].state = "sending".into();
        assert_eq!(can_click(&c, 1), None);
        assert_eq!(poll(&c), None);
        c.delivery[0].retry = None;
        c.delivery[0].state = "retrying".into();
        assert_eq!(can_click(&c, 1), None);
    }
}

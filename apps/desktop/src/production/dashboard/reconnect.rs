//! Two-step confirmation for one already-publishing output. A connection
//! number is valid only inside one authenticated worker session.
use eframe::egui;
use std::time::{Duration, Instant};

struct Review {
    session: String,
    destination: String,
    connection: i64,
    since: Instant,
}

#[derive(Default)]
pub(crate) struct Panel {
    review: Option<Review>,
}

impl Panel {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        id: &str,
        number: usize,
        connection: Option<i64>,
        available: bool,
    ) -> Option<i64> {
        if self.review.as_ref().is_some_and(|r| {
            Some(r.session.as_str()) != session
                || r.since.elapsed() >= Duration::from_secs(10)
                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                || (r.destination == id && (!available || Some(r.connection) != connection))
        }) {
            self.review = None;
        }
        let session = session.filter(|s| !s.is_empty())?;
        let connection = connection.filter(|n| *n > 0)?;
        if !available {
            return None;
        }
        ui.push_id(("reconnect",session,id,connection),|ui|{
            if self.review.as_ref().is_some_and(|r|r.destination==id){
                ui.colored_label(ui.visuals().warn_fg_color,format!(
                    "目标 {number} · 连接 {connection} 会中断，平台可能结束本场。其他线路和录像继续。"));
                return ui.horizontal_wrapped(|ui|{
                    if ui.button(format!("确认重连目标 {number}")).clicked(){
                        self.review=None;
                        return Some(connection);
                    }
                    if ui.button("取消重连").clicked(){self.review=None;}
                    None
                }).inner;
            }
            if ui.small_button(format!("重连目标 {number}…")).on_hover_text(
                "本机仍在发送，但播放端没有恢复时，可单独重建这一路推流连接。").clicked(){
                self.review=Some(Review{session:session.into(),destination:id.into(),connection,since:Instant::now()});
                ui.ctx().request_repaint_after(Duration::from_secs(10));
            }
            None
        }).inner
    }
}

#[test]
fn old_session_stale_snapshot_replacement_and_timeout_drop_the_confirmation() {
    let ctx = egui::Context::default();
    for (session, link, fresh, expired) in [
        (Some("other"), Some(8), true, false),
        (Some("live"), Some(9), true, false),
        (Some("live"), None, true, false),
        (None, Some(8), true, false),
        (Some("live"), Some(8), false, false),
        (Some("live"), Some(8), true, true),
    ] {
        let mut panel = Panel {
            review: Some(Review {
                session: "live".into(),
                destination: "target".into(),
                connection: 8,
                since: Instant::now() - Duration::from_secs(if expired { 11 } else { 0 }),
            }),
        };
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(panel.show(ui, session, "target", 1, link, fresh).is_none())
            });
        });
        assert!(panel.review.is_none());
    }
}

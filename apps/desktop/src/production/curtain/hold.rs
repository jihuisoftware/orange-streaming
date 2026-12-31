use super::{Duration, Edit, Instant, Panel, Status, Value, egui};
use orange_program::scene::capture::curtain::hold::{Phase, View};

pub(super) struct Context<'a> {
    pub session: &'a str,
    pub version: u64,
    pub gate: Option<u64>,
    pub enabled: bool,
}
pub(super) struct Review {
    session: String,
    version: u64,
    gate: u64,
    revision: u64,
    layer: u32,
    pub(super) started: Instant,
}

impl Panel {
    pub(super) fn show_holds(
        &mut self,
        ui: &mut egui::Ui,
        scene: &Value,
        status: Status,
        ctx: Context<'_>,
    ) -> Option<Edit> {
        let Ok(rows) = serde_json::from_value::<Vec<View>>(scene["capture_holds"].clone()) else {
            self.thaw = None;
            return None;
        };
        if rows.is_empty() {
            self.thaw = None;
            return None;
        }
        let can_edit = |row: &View| {
            ctx.enabled
                && ctx.gate.is_some()
                && !status.pending
                && scene["pending"] == false
                && row.enabled
                && !status.mask.blocked(row.group)
        };
        if self.thaw.as_ref().is_some_and(|r| {
            r.session != ctx.session
                || r.version != ctx.version
                || Some(r.gate) != ctx.gate
                || r.revision != status.revision
                || !rows
                    .iter()
                    .any(|v| v.layer == r.layer && v.phase != Phase::Live && can_edit(v))
                || r.started.elapsed() >= Duration::from_secs(10)
                || ui.input(|i| i.key_pressed(egui::Key::Escape))
        }) {
            self.thaw = None;
        }
        for row in &rows {
            let label = match row.phase {
                Phase::Live => continue,
                Phase::Frozen => "画面已定格",
                Phase::Blank => "定格帧已清空，保持占位",
            };
            if !status.pending {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("图层 #{} · {label} · 声音不变", row.layer),
                );
            }
        }
        let mut command = None;
        let section=egui::CollapsingHeader::new("采集画面定格").id_salt(("capture-holds",ctx.session)).show(ui,|ui|{
            ui.weak("只定格本次场景里的指定图层，横竖屏和录像同步。设备仍在采集，声音和其他图层继续。切到新场景后不继承。");
            ui.weak("定格不用于隐私保护。需要隐藏整个来源类别时，请用采集画面遮挡。");
            for row in rows{
                let layer=row.layer;
                let gate=ctx.gate.unwrap_or_default();
                let edit=|frozen|Edit::SetFrozen{layer,frozen,version:ctx.version,gate,revision:status.revision,seen_ms:status.now_ms};
                ui.horizontal_wrapped(|ui|{
                    ui.label(format!("图层 #{layer} · {}",row.group.label()));
                    if row.phase==Phase::Live{
                        if ui.add_enabled(can_edit(&row),egui::Button::new(format!("定格 #{layer}"))).on_disabled_hover_text("请检查图层锁定、来源、遮挡和定格内存上限。").clicked(){
                            command=Some(edit(true));self.thaw=None;
                        }
                    }else if self.thaw.as_ref().is_some_and(|r|r.layer==layer){
                        ui.strong("恢复会立即显示当前输入，延迟从此刻重新建立。请先核对来源。");
                        if ui.button(format!("确认恢复实时 #{layer}")).clicked(){
                            command=Some(edit(false));
                            self.thaw=None;
                        }
                        if ui.button("取消恢复实时").clicked(){self.thaw=None;}
                    }else if ui.add_enabled(can_edit(&row),egui::Button::new(format!("恢复实时 #{layer}…"))).on_disabled_hover_text("请先恢复来源，结束切场并解除备用及对应遮挡。").clicked(){
                        self.thaw=Some(Review{session:ctx.session.into(),version:ctx.version,gate,layer,revision:status.revision,started:Instant::now()});
                    }
                });
            }
        });
        if section.body_returned.is_none() {
            self.thaw = None;
        }
        command
    }
}

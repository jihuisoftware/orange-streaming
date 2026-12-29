//! Keep navigation and unsent local-time edits separate from the booking
//! form. No desktop clock can grant permission to change an active show.
use super::{
    Action, Calendar, Local, NaiveDateTime, Role, SchedulePage, Show, TimeZone, egui, local_time,
};
use chrono::Utc;

#[derive(Default)]
pub(super) struct Panel {
    number: String,
    draft: Option<Draft>,
}
struct Draft {
    id: i64,
    revision: i64,
    input: String,
}

impl Panel {
    pub(super) fn close(&mut self) {
        self.draft = None;
    }
    pub(super) fn editing(&self, id: i64) -> bool {
        self.draft.as_ref().is_some_and(|d| d.id == id)
    }
    pub(super) fn reconcile(&mut self, cal: &Calendar) {
        if let Some(edit) = &self.draft
            && !cal.shows.iter().any(|s| {
                s.id == edit.id
                    && s.time_revision == Some(edit.revision)
                    && s.state == "queued"
                    && s.attempts == 0
            })
        {
            self.close();
        }
    }
    pub(super) fn browse(
        &mut self,
        ui: &mut egui::Ui,
        cal: &Calendar,
        status: &mut String,
    ) -> Option<Action> {
        let page = cal.page?;
        let mut selected = None;
        ui.horizontal_wrapped(|ui| {
            if page != SchedulePage::Home && ui.button("返回常用排期").clicked() {
                selected = Some(SchedulePage::Home);
            }
            if ui.button("按编号浏览").clicked() {
                selected = Some(SchedulePage::Recent { before: None });
            }
            if cal.more
                && let Some(last) = cal.shows.last()
                && ui.button("更早 50 场").clicked()
            {
                selected = Some(SchedulePage::Recent {
                    before: Some(last.id),
                });
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.number)
                    .desired_width(110.)
                    .char_limit(19)
                    .hint_text("场次编号"),
            );
            if ui.button("查找场次").clicked() {
                if let Some(id) = self.number.trim().parse::<i64>().ok().filter(|id| *id > 0) {
                    selected = Some(SchedulePage::Exact { id });
                } else {
                    *status = "请输入有效的场次编号".into();
                }
            }
        });
        match page {
            SchedulePage::Home => {}
            SchedulePage::Recent { .. } => {
                ui.strong(format!("按编号从新到旧 · 本页 {} 场", cal.shows.len()));
            }
            SchedulePage::Exact { id } => {
                ui.strong(format!("查找结果 · 场次 #{id}"));
            }
            SchedulePage::Series { id } => {
                ui.strong(format!(
                    "场次 #{id} 所在批次 · 按原排期顺序显示，共 {} 场",
                    cal.shows.len()
                ));
            }
        }
        selected.map(|page| Action::BrowseCalendar {
            room: cal.room,
            page,
        })
    }

    pub(super) fn row(&mut self, ui: &mut egui::Ui, s: &Show, role: Role) -> Option<Action> {
        let mut op = None;
        ui.push_id(("schedule-time",s.id),|ui|{
            if let Some(number)=s.series_number{
                ui.horizontal_wrapped(|ui|{
                    ui.label(format!("重复排期 · 原第 {number} 场"));
                    if ui.small_button("查看同批次").clicked(){
                        op=Some(Action::BrowseCalendar{room:s.room,page:SchedulePage::Series{id:s.id}});
                    }
                });
            }
            let Some(revision)=s.time_revision else{return;};
            if revision>0{ui.weak(format!("已改期 {revision} 次"));}
            if role==Role::Viewer||s.state!="queued"||s.attempts!=0||s.starts<=Utc::now().timestamp(){
                if self.editing(s.id){self.close();}
                return;
            }
            if !self.editing(s.id){
                if ui.button("调整开播时间…").clicked(){
                    self.draft=Some(Draft{id:s.id,revision,input:Local.timestamp_opt(s.starts,0).single()
                        .map(|v|v.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default()});
                }
                return;
            }
            let Some(draft)=self.draft.as_mut() else{return;};
            ui.label("新开播时间（本机时间，年-月-日 时:分:秒）");
            ui.text_edit_singleline(&mut draft.input);
            let proposed=NaiveDateTime::parse_from_str(draft.input.trim(),"%Y-%m-%d %H:%M:%S").ok()
                .and_then(|t|Local.from_local_datetime(&t).single())
                .map(|v|v.timestamp());
            let now=Utc::now().timestamp();
            let valid=proposed.filter(|&v|v>now&&v<=now+366*86400&&v!=s.starts);
            if let Some(start)=valid && let Some(end)=s.ends.checked_sub(s.starts).and_then(|secs|start.checked_add(secs)){
                ui.strong(format!("场次 #{} 将改为 {} 至 {}",s.id,local_time(start),local_time(end)));
                ui.weak("只调整本场，保留原时长、节目版本、线路和计费单价。跨月将按新开播时间重新核对 UTC 月预算。");
                if ui.button("确认本场改期").clicked(){
                    op=Some(Action::Reschedule{id:s.id,expected:draft.revision,start});
                }
            }else if proposed!=Some(s.starts){
                ui.colored_label(ui.visuals().warn_fg_color,"请填写未来 366 天内唯一有效的本机时间，避开夏令时缺失或重复的时刻。");
            }
            if ui.button("放弃改期").clicked(){self.close();}
        });
        op
    }
}
